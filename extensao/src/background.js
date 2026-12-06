// Service worker da Lalia Leitor. Dono do estado de leitura, do token e das vozes.
// Regra: o token fica aqui e nunca vai para content script nem para o painel.
import { frasesComIntervalo } from './frases.js';
import { limpar } from './limpeza.js';
import { chavePagina, guardarPosicao, lerPosicao } from './posicao.js';
import { juntarWav } from './wav.js';
import { ehIngles } from './traducao.js';
import * as api from './api.js';

const ORIGEM_EXTENSAO = new URL(chrome.runtime.getURL('')).origin;
const CHAVE_ESTADO = 'estado';
// Tradução é opt-in: liga no painel. Fica em storage.local (preferência, sem dado sensível).
const CHAVE_TRADUCAO = 'traducaoLigada';
const CHAVE_TEXTO = 'texto';
const CHAVE_POSICOES = 'posicoes';
const CHAVE_TOKEN = 'tokenApp';
const SITES_IA = ['https://chatgpt.com/*', 'https://claude.ai/*', 'https://gemini.google.com/*'];
// storage.session tem 10 MB; o texto fica bem abaixo disso.
const MAX_TEXTO = 3_000_000;
// Mensagens do Chrome são limitadas a 64 MB; o WAV vai em base64 (+33%).
const MAX_WAV = 40 * 1024 * 1024;
// Resumo abaixo disso nem vale: o app só resume texto maior que 1.500 caracteres.
const MIN_RESUMO = 1500;
// Sem chrome.tts, a voz do sistema vira um aviso,
// em vez de derrubar o service worker na primeira chamada.
const tts = globalThis.chrome?.tts ?? {
  speak: (_texto, opcoes) => opcoes?.onEvent?.({ type: 'error' }),
  stop() {},
  pause() {},
  resume() {},
  getVoices: (ok) => ok([]),
};

// ---------- token ----------
// Content scripts leem chrome.storage.local (e setAccessLevel só existe para session).
// O token mora no IndexedDB da origem da extensão, que nenhum content script alcança.
function banco() {
  return new Promise((ok, falha) => {
    const r = indexedDB.open('lalia', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('segredos');
    r.onsuccess = () => ok(r.result);
    r.onerror = () => falha(r.error);
  });
}

async function segredo(modo, fazer) {
  const db = await banco();
  try {
    return await new Promise((ok, falha) => {
      const tx = db.transaction('segredos', modo);
      const r = fazer(tx.objectStore('segredos'));
      tx.oncomplete = () => ok(r.result);
      tx.onerror = () => falha(tx.error);
    });
  } finally {
    db.close();
  }
}

const lerToken = () => segredo('readonly', (s) => s.get(CHAVE_TOKEN));
const gravarToken = (t) => segredo('readwrite', (s) => s.put(t, CHAVE_TOKEN));
const apagarToken = () => segredo('readwrite', (s) => s.delete(CHAVE_TOKEN));

// Versão anterior guardava o token em storage.local: tira de lá.
chrome.storage.local.remove(CHAVE_TOKEN).catch(() => {});

// ---------- menus e painel ----------
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: 'ler-selecao', title: 'Ler seleção com a Lalia', contexts: ['selection'] });
    chrome.contextMenus.create({ id: 'ler-daqui', title: 'Ler a partir daqui', contexts: ['page'] });
    chrome.contextMenus.create({ id: 'ler-pagina', title: 'Ler esta página', contexts: ['page'] });
  });
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  // Chamado logo no clique: abrir o painel exige gesto do usuário.
  if (tab?.id !== undefined) chrome.sidePanel?.open({ tabId: tab.id })?.catch(() => {});
  const modo = { 'ler-selecao': 'selecao', 'ler-daqui': 'daqui', 'ler-pagina': 'pagina' }[info.menuItemId];
  if (modo && tab?.id !== undefined) iniciar(tab.id, modo).catch((e) => informar(String(e.message || e)));
});

// Sem side panel (Chromium antigo ou API cortada), o painel abre como popup do ícone.
if (chrome.sidePanel) chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: true }).catch(() => {});
else chrome.action?.setPopup({ popup: 'painel.html' }).catch(() => {});

// Aba fechada: para na hora (a navegação é pega quando o destaque falha).
chrome.tabs.onRemoved.addListener(async (tabId) => {
  const e = await lerEstado();
  if (e.rodando && e.tabId === tabId) await parar();
});

// ---------- mensagens (só de páginas da própria extensão) ----------
function daExtensao(sender) {
  return sender.id === chrome.runtime.id && !!sender.url && new URL(sender.url).origin === ORIGEM_EXTENSAO;
}

chrome.runtime.onMessage.addListener((msg, sender, responder) => {
  if (!daExtensao(sender)) return false;
  if (msg?.origem === 'offscreen') {
    if (msg.acao === 'fimFrase') avancar(1).catch((e) => informar(String(e?.message || e)));
    return false;
  }
  if (msg?.alvo === 'offscreen' || msg?.acao === 'destacarDocumento') return false; // não são para cá
  tratar(msg)
    .then((r) => responder({ ok: true, ...r }))
    .catch((e) => responder({ ok: false, erro: String(e?.message || e) }));
  return true;
});

async function tratar(msg) {
  switch (msg?.acao) {
    case 'estado':
      return { estado: await lerEstado() };
    case 'iniciar':
      return iniciar(inteiroValido(msg.tabId), msg.modo, msg.traduzir === true);
    case 'tocar':
      return retomarOuTocar();
    case 'pausar':
      return pausar();
    case 'anterior':
      return mover(-1);
    case 'proxima':
      return mover(1);
    case 'velocidade':
      return ajustar({ velocidade: Math.min(4, Math.max(0.5, Number(msg.valor) || 1)) });
    case 'voz':
      return ajustar({ voz: typeof msg.voz === 'string' ? msg.voz.slice(0, 200) : '', motor: msg.motor === 'local' ? 'local' : 'tts' });
    case 'parar':
      return parar();
    case 'lerDocumento':
      return lerDocumento(msg.frases, msg.titulo);
    case 'vozes':
      return { tts: await vozesTts(), local: await vozesLocal() };
    case 'parear':
      return parear(String(msg.codigo || '').replace(/\D/g, '').slice(0, 6));
    case 'exportarWav':
      return exportarWav(inteiroValido(msg.tabId));
    case 'ouvirUltima':
      return ouvirUltimaResposta(inteiroValido(msg.tabId));
    case 'permissoes':
      return { concedidas: await permissoesConcedidas() };
    case 'traducaoLigada':
      return definirTraducaoLigada(msg.valor === true);
    case 'traduzir':
      return traduzir(msg.valor !== false);
    case 'disponibilidade':
      return disponibilidade();
    case 'resumir':
      return resumirAba(inteiroValido(msg.tabId));
    case 'ouvirDepois':
      return ouvirDepois(inteiroValido(msg.tabId));
    default:
      throw new Error('ação desconhecida');
  }
}

function inteiroValido(v) {
  const n = Number(v);
  if (!Number.isInteger(n) || n < 0) throw new Error('aba inválida');
  return n;
}

// ---------- estado (sobrevive a o worker dormir) ----------
// O estado é pequeno e muda a cada frase; o texto vai em outra chave, gravado uma vez.
async function lerEstado() {
  const { [CHAVE_ESTADO]: e } = await chrome.storage.session.get(CHAVE_ESTADO);
  return e ?? { rodando: false, pausado: false, i: 0, n: 0, velocidade: 1, motor: 'tts', voz: '', titulo: '', erro: '', traduzir: false, ingles: false, amostra: '' };
}

// Gravações em fila: o fim de frase, a velocidade e os botões chegam juntos e não podem se perder.
let fila = Promise.resolve();
function salvarEstado(patch) {
  const p = fila.then(async () => {
    const atual = await lerEstado();
    const novo = { ...atual, ...(typeof patch === 'function' ? patch(atual) : patch) };
    await chrome.storage.session.set({ [CHAVE_ESTADO]: novo });
    return novo;
  });
  fila = p.catch(() => {});
  return p;
}

async function informar(texto) {
  await salvarEstado({ erro: texto }).catch(() => {});
}

// texto: { base, frases } com frases [inicio, fim] no base; ou { lista } com as frases prontas.
async function guardarTexto(t) {
  await chrome.storage.session.set({ [CHAVE_TEXTO]: t });
}

async function lerTexto() {
  const { [CHAVE_TEXTO]: t } = await chrome.storage.session.get(CHAVE_TEXTO);
  return t ?? { lista: [] };
}

function fraseDe(t, i) {
  if (t.lista) return t.lista[i] ?? '';
  const f = t.frases[i];
  return f ? t.base.slice(f[0], f[1]) : '';
}

function paraFala(bruto) {
  return limpar(bruto.replace(/\s+/g, ' '));
}

// ---------- leitura de páginas ----------
async function garantirScript(tabId) {
  try {
    await chrome.scripting.executeScript({ target: { tabId }, files: ['src/conteudo.js'] });
  } catch {
    throw new Error(
      'a Lalia não tem acesso a esta aba. Clique com o botão direito na página e escolha "Ler esta página", ou clique no ícone da Lalia nela',
    );
  }
}

async function iniciar(tabId, modo, traduzirPedido = false) {
  if (!['pagina', 'selecao', 'daqui'].includes(modo)) throw new Error('modo inválido');
  await parar();
  await garantirScript(tabId);
  // Depois da injeção: sem acesso à aba, tab.url nem vem.
  const tab = await chrome.tabs.get(tabId);
  if (!tab.url || !/^https?:/.test(tab.url)) throw new Error('esta página não pode ser lida');
  const r = await chrome.tabs.sendMessage(tabId, { acao: 'texto', modo });
  if (!r || r.erro) throw new Error(r?.erro || 'não consegui ler a página');
  if (r.texto.length > MAX_TEXTO) throw new Error('página grande demais; selecione um trecho');
  const frases = frasesComIntervalo(r.texto.slice(r.inicio, r.fim)).map((f) => [f.inicio + r.inicio, f.fim + r.inicio]);
  if (frases.length === 0) throw new Error('não há texto para ler aqui');
  const chave = await chavePagina(tab.url);
  const { [CHAVE_POSICOES]: mapa = {} } = await chrome.storage.local.get(CHAVE_POSICOES);
  // Seleção e "a partir daqui" já começam no ponto certo; a página volta de onde parou.
  const i = modo === 'pagina' ? Math.min(lerPosicao(mapa, chave), frases.length - 1) : 0;
  await guardarTexto({ base: r.texto, frases });
  // Amostra curta: o painel decide se oferece "Ler em português" (detector do Chrome, se houver).
  const amostra = r.texto.slice(r.inicio, r.inicio + 400);
  await salvarEstado({
    rodando: true, pausado: false, erro: '', tabId, chave, modo, titulo: tab.title || '',
    fonte: 'pagina', i, n: frases.length, traduzir: traduzirPedido && (await traducaoLigada()), amostra, ingles: ehIngles(amostra),
  });
  await tocarAtual();
  return { estado: await lerEstado() };
}

// Documento (PDF/EPUB) aberto no leitor.html: a lista de frases vem da própria página.
async function lerDocumento(lista, titulo) {
  if (!Array.isArray(lista) || lista.length === 0) throw new Error('nada para ler');
  // Cada frase cabe num pedido ao app (2.000 caracteres); o índice tem de bater com o do leitor.
  const frases = lista.map((t) => (typeof t === 'string' ? Array.from(t).slice(0, 2000).join('') : ''));
  if (frases.reduce((s, t) => s + t.length, 0) > MAX_TEXTO) throw new Error('arquivo grande demais para ler de uma vez');
  await parar();
  await guardarTexto({ lista: frases });
  await salvarEstado({
    rodando: true, pausado: false, erro: '', tabId: undefined, chave: null, modo: 'documento',
    titulo: String(titulo || 'Documento').slice(0, 120), fonte: 'documento', i: 0, n: frases.length,
  });
  await tocarAtual();
  return { estado: await lerEstado() };
}

// Cada frase nova ganha um número; respostas atrasadas de frases antigas são descartadas.
let geracao = 0;
// Frase que este worker mandou falar. Se o worker morreu na pausa, fica null e a frase recomeça.
let falando = null;

// ponytail: mantém o worker vivo enquanto fala, porque o callback do chrome.tts morre com ele.
// Troque por chrome.tts com eventos persistentes se o Chrome um dia oferecer.
let manterVivo = null;
function ligarVida() {
  manterVivo ??= setInterval(() => chrome.runtime.getPlatformInfo(), 20_000);
}
function desligarVida() {
  clearInterval(manterVivo);
  manterVivo = null;
}

// Lê uma frase: destaca na página e fala (voz do sistema ou do app).
async function tocarAtual() {
  const g = ++geracao;
  falando = null;
  const e = await lerEstado();
  if (!e.rodando) return;
  if (e.i >= e.n) return finalizar();
  const t = await lerTexto();
  let texto = paraFala(fraseDe(t, e.i));
  if (texto.length === 0) return avancar(1);
  if (e.fonte === 'pagina' && e.tabId !== undefined) {
    const f = t.frases[e.i];
    const ok = await chrome.tabs.sendMessage(e.tabId, { acao: 'destacar', inicio: f[0], fim: f[1] }).catch(() => null);
    // Sem resposta: a aba navegou ou fechou, e o texto guardado não vale mais.
    if (!ok) {
      await parar();
      return informar('a página mudou ou foi fechada; leitura parada');
    }
  }
  if (e.fonte === 'documento') {
    // Quem mostra o documento (leitor.html) desenha o destaque; o service worker não tem a página.
    chrome.runtime.sendMessage({ acao: 'destacarDocumento', i: e.i }).catch(() => {});
  }
  if (e.chave) {
    const { [CHAVE_POSICOES]: mapa = {} } = await chrome.storage.local.get(CHAVE_POSICOES);
    await chrome.storage.local.set({ [CHAVE_POSICOES]: guardarPosicao(mapa, e.chave, e.i) });
  }
  // Tradução: a frase sai em português; o destaque continua no original (já marcado acima).
  if (e.traduzir && e.fonte === 'pagina') {
    let pt;
    try {
      pt = await pedirTraducao(e, texto);
    } catch (err) {
      if (g !== geracao) return;
      await informar(String(err?.message || err));
      await salvarEstado({ pausado: true });
      return desligarVida();
    }
    if (g !== geracao) return;
    if (!pt.trim()) return avancar(1);
    texto = pt;
    // Adianta a próxima frase; falha aqui não para a leitura.
    const prox = paraFala(fraseDe(t, e.i + 1));
    if (prox) pedirTraducao(e, prox).catch(() => {});
  }
  if (g !== geracao) return;
  falando = e.i;
  ligarVida();
  if (e.motor === 'local') return tocarLocal(texto, e, t, g);
  return tocarTts(texto, e);
}

function tocarTts(texto, e) {
  tts.speak(texto, {
    lang: 'pt-BR',
    rate: e.velocidade,
    voiceName: e.motor === 'tts' && e.voz ? e.voz : undefined,
    enqueue: false,
    onEvent: (ev) => {
      if (ev.type === 'end') avancar(1).catch((err) => informar(String(err?.message || err)));
      if (ev.type === 'error') informar('a voz do sistema falhou');
    },
  });
}

// Áudio já pedido ao app, por índice de frase. Chave inclui voz e velocidade: mudou, descarta.
const audioAdiantado = new Map();

function chaveAudio(e, i) {
  return `${e.voz}|${e.velocidade}|${i}`;
}

// Pede o áudio da frase atual (ou usa o adiantado) e já pede a próxima, para não ter buraco.
// Se o app falhar, a frase sai pela voz do sistema e a leitura segue.
async function tocarLocal(texto, e, t, g) {
  const token = await lerToken();
  if (!token) {
    await informar('app não pareado; usando a voz do sistema');
    return tocarTts(texto, e);
  }
  if (!chrome.offscreen) {
    await informar('este navegador não toca a voz do app; usando a voz do sistema');
    return tocarTts(texto, e);
  }
  const voz = e.voz || 'padrao';
  const atual = audioAdiantado.get(chaveAudio(e, e.i)) ?? api.falar({ token, texto, voz, velocidade: e.velocidade });
  audioAdiantado.delete(chaveAudio(e, e.i));
  // ponytail: na leitura traduzida não adianta o áudio da próxima frase (ela ainda não está em português).
  const t2 = e.traduzir ? '' : paraFala(fraseDe(t, e.i + 1));
  if (t2) audioAdiantado.set(chaveAudio(e, e.i + 1), api.falar({ token, texto: t2, voz, velocidade: e.velocidade }).catch(() => null));
  let wav = null;
  let motivo = '';
  try {
    wav = await atual;
  } catch (err) {
    motivo = String(err?.message || err);
    if (err?.status === 401) await apagarToken();
  }
  if (g !== geracao) return;
  if (!wav) {
    await informar(`${motivo || 'o app não respondeu'}; usando a voz do sistema`);
    return tocarTts(texto, e);
  }
  // Pausado enquanto o áudio chegava: não toca; ao retomar, a frase é pedida de novo.
  if ((await lerEstado()).pausado) {
    falando = null;
    return;
  }
  await tocarNoOffscreen(wav);
}

async function avancar(delta) {
  const e = await salvarEstado((a) => (a.rodando ? { i: Math.max(0, Math.min(a.n, a.i + delta)) } : {}));
  if (!e.rodando) return;
  return tocarAtual();
}

async function mover(delta) {
  tts.stop();
  await pararOffscreen();
  await salvarEstado({ pausado: false });
  await avancar(delta);
  return { estado: await lerEstado() };
}

async function retomarOuTocar() {
  const e = await lerEstado();
  if (!e.rodando) return { estado: e };
  if (e.pausado) {
    await salvarEstado({ pausado: false });
    let retomou = false;
    if (falando === e.i) {
      if (e.motor === 'tts') {
        tts.resume();
        retomou = true;
      } else if (await offscreenExiste()) {
        // O Chrome fecha o offscreen 30 s depois que o som para; aí não há o que retomar.
        const r = await chrome.runtime.sendMessage({ alvo: 'offscreen', acao: 'retomar' }).catch(() => null);
        retomou = !!r?.tocando;
      }
    }
    if (retomou) ligarVida();
    else {
      tts.stop();
      await tocarAtual();
    }
  }
  return { estado: await lerEstado() };
}

async function pausar() {
  const e = await lerEstado();
  if (!e.rodando) return { estado: e };
  tts.pause();
  if (await offscreenExiste()) await chrome.runtime.sendMessage({ alvo: 'offscreen', acao: 'pausar' }).catch(() => {});
  await salvarEstado({ pausado: true });
  desligarVida();
  return { estado: await lerEstado() };
}

async function ajustar(patch) {
  // Velocidade e voz valem a partir da próxima frase; a atual termina como começou.
  await salvarEstado(patch);
  return { estado: await lerEstado() };
}

// ---------- tradução (opt-in) ----------
// A Translator API não roda em service worker: a frase vai ao painel aberto e volta traduzida.
// Sem painel, a leitura pausa e avisa; é só abrir o painel e tocar de novo.
async function pedirTraducao(e, texto) {
  const r = await chrome.runtime
    .sendMessage({ origem: 'sw', acao: 'traduzirFrase', chave: e.chave || '', texto })
    .catch(() => null);
  if (!r) throw new Error('abra o painel da Lalia para ouvir em português');
  if (!r.ok) throw new Error(r.erro || 'não consegui traduzir esta frase');
  return r.texto;
}

async function traducaoLigada() {
  const { [CHAVE_TRADUCAO]: ligada } = await chrome.storage.local.get(CHAVE_TRADUCAO);
  return ligada === true;
}

async function definirTraducaoLigada(valor) {
  await chrome.storage.local.set({ [CHAVE_TRADUCAO]: valor });
  // Áudio já baixado em inglês (ou em português, ao desligar) não pode tocar na frase seguinte.
  audioAdiantado.clear();
  if (!valor) await salvarEstado({ traduzir: false });
  return { estado: await lerEstado() };
}

// Liga ou desliga a tradução da leitura atual; se estiver tocando, a frase atual sai de novo em português.
async function traduzir(valor) {
  if (valor && !(await traducaoLigada())) throw new Error('ative a tradução no painel primeiro');
  audioAdiantado.clear();
  await salvarEstado({ traduzir: valor });
  const e = await lerEstado();
  if (e.rodando && !e.pausado && e.fonte === 'pagina') return mover(0);
  return { estado: e };
}

async function parar() {
  geracao++;
  falando = null;
  desligarVida();
  tts.stop();
  audioAdiantado.clear();
  await fecharOffscreen();
  const e = await lerEstado();
  if (e.tabId !== undefined && e.fonte === 'pagina') {
    chrome.tabs.sendMessage(e.tabId, { acao: 'limpar' }).catch(() => {});
  }
  await salvarEstado({ rodando: false, pausado: false, tocando: '' });
  return { estado: await lerEstado() };
}

async function finalizar() {
  const e = await lerEstado();
  if (e.chave) {
    const { [CHAVE_POSICOES]: mapa = {} } = await chrome.storage.local.get(CHAVE_POSICOES);
    await chrome.storage.local.set({ [CHAVE_POSICOES]: guardarPosicao(mapa, e.chave, 0) });
  }
  await parar();
}

// ---------- vozes ----------
function vozesTts() {
  return new Promise((ok) =>
    tts.getVoices((vs) => ok((vs || []).filter((v) => /^pt/i.test(v.lang || '')).map((v) => ({ id: v.voiceName, nome: v.voiceName })))),
  );
}

async function vozesLocal() {
  const token = await lerToken();
  if (!token) return [];
  return api.vozes(token).catch(() => []);
}

// ---------- pareamento e áudio do app ----------
async function parear(codigo) {
  if (!/^\d{6}$/.test(codigo)) throw new Error('o código tem 6 números');
  const token = await api.parear(codigo);
  await gravarToken(token);
  return { pareado: true };
}

async function offscreenExiste() {
  // runtime.getContexts é do Chrome 116; sem ele, garantirOffscreen cria e ignora o erro de "já existe".
  if (!chrome.runtime.getContexts) return false;
  const contextos = await chrome.runtime.getContexts({ contextTypes: ['OFFSCREEN_DOCUMENT'] }).catch(() => []);
  return contextos.length > 0;
}

let criandoOffscreen = null;
async function garantirOffscreen() {
  if (await offscreenExiste()) return;
  criandoOffscreen ??= chrome.offscreen
    .createDocument({
      url: 'offscreen.html',
      reasons: ['AUDIO_PLAYBACK'],
      justification: 'Tocar o áudio da voz do app Lalia',
    })
    .catch((err) => {
      if (!/single offscreen/i.test(String(err?.message))) throw err;
    })
    .finally(() => {
      criandoOffscreen = null;
    });
  await criandoOffscreen;
}

async function pararOffscreen() {
  if (await offscreenExiste()) await chrome.runtime.sendMessage({ alvo: 'offscreen', acao: 'parar' }).catch(() => {});
}

async function fecharOffscreen() {
  if (await offscreenExiste()) await chrome.offscreen.closeDocument().catch(() => {});
}

async function tocarNoOffscreen(arrayBuffer) {
  await garantirOffscreen();
  await chrome.runtime.sendMessage({ alvo: 'offscreen', acao: 'tocar', wav: bytesParaBase64(new Uint8Array(arrayBuffer)) });
}

function bytesParaBase64(bytes) {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

// ---------- resumir e ouvir depois (pedem o app pareado) ----------
// 401 quer dizer que o app não reconhece mais o token: esquece o token e deixa o erro subir.
async function comToken(fazer) {
  try {
    return await fazer();
  } catch (err) {
    if (err?.status === 401) await apagarToken();
    throw err;
  }
}

// Mostra o botão só com IA ligada no app e token que ainda vale. Pareado não basta: saude não confere token.
async function disponibilidade() {
  const token = await lerToken();
  if (!token) return { disponivel: false };
  const s = await api.saude().catch(() => null);
  if (s?.ia !== true) return { disponivel: false };
  try {
    await api.vozes(token);
    return { disponivel: true };
  } catch (err) {
    if (err?.status === 401) await apagarToken();
    return { disponivel: false };
  }
}

// Seleção se houver; senão, a página inteira. Devolve o texto e os dados da aba.
async function textoDaAba(tabId) {
  await garantirScript(tabId);
  let r = await chrome.tabs.sendMessage(tabId, { acao: 'texto', modo: 'selecao' });
  if (!r || r.erro) r = await chrome.tabs.sendMessage(tabId, { acao: 'texto', modo: 'pagina' });
  if (!r || r.erro) throw new Error(r?.erro || 'não consegui ler a página');
  const texto = r.texto.slice(r.inicio, r.fim);
  if (texto.trim().length === 0) throw new Error('não há texto para ler aqui');
  const tab = await chrome.tabs.get(tabId);
  return { texto, titulo: tab.title || '', url: tab.url || '' };
}

// Pede o resumo ao app (que chama a IA) e lê o resumo em voz alta, como um documento de uma frase por vez.
async function resumirAba(tabId) {
  const token = await lerToken();
  if (!token) throw new Error('pareie o app para resumir');
  const { texto, titulo } = await textoDaAba(tabId);
  if (Array.from(texto).length < MIN_RESUMO) {
    throw new Error('texto curto demais para resumir (menos de 1.500 caracteres); use "Ler" para ouvir direto');
  }
  const corte = Array.from(texto).slice(0, api.MAX_RESUMO).join('');
  const resumo = await comToken(() => api.resumir({ token, texto: corte }));
  const lista = frasesComIntervalo(resumo).map((f) => paraFala(f.texto)).filter(Boolean);
  if (lista.length === 0) throw new Error('o resumo veio vazio');
  return lerDocumento(lista, `Resumo: ${titulo || 'página'}`);
}

// Manda o texto (seleção ou página) para a fila "Ouvir depois" do app.
async function ouvirDepois(tabId) {
  const token = await lerToken();
  if (!token) throw new Error('pareie o app para usar "Ouvir depois"');
  const { texto, titulo, url } = await textoDaAba(tabId);
  const r = await comToken(() => api.fila({ token, titulo, texto, url }));
  return {
    mensagem: r.cortado ? 'Salvo na fila do app. O texto era longo e foi cortado para caber.' : 'Salvo na fila do app.',
  };
}

// ---------- exportar WAV ----------
// Exporta a seleção, se houver; senão, a página.
async function exportarWav(tabId) {
  const token = await lerToken();
  if (!token) throw new Error('pareie o app para exportar');
  await garantirScript(tabId);
  let r = await chrome.tabs.sendMessage(tabId, { acao: 'texto', modo: 'selecao' });
  if (!r || r.erro) r = await chrome.tabs.sendMessage(tabId, { acao: 'texto', modo: 'pagina' });
  if (!r || r.erro) throw new Error(r?.erro || 'não consegui ler a página');
  const trechos = agruparPara2000(frasesComIntervalo(r.texto.slice(r.inicio, r.fim)).map((f) => paraFala(f.texto)).filter(Boolean));
  if (trechos.length === 0) throw new Error('não há texto para exportar');
  const e = await lerEstado();
  const arquivos = [];
  let total = 0;
  for (const t of trechos) {
    const wav = new Uint8Array(await api.falar({ token, texto: t, voz: e.motor === 'local' && e.voz ? e.voz : 'padrao', velocidade: e.velocidade }));
    total += wav.length;
    if (total > MAX_WAV) throw new Error('áudio longo demais para um arquivo; selecione um trecho menor');
    arquivos.push(wav);
  }
  return { base64: bytesParaBase64(juntarWav(arquivos)), nome: 'lalia-leitura.wav' };
}

function agruparPara2000(frases) {
  const saida = [];
  let atual = '';
  for (const f of frases) {
    const junto = atual ? `${atual} ${f}` : f;
    if (Array.from(junto).length <= 2000) atual = junto;
    else {
      if (atual) saida.push(atual);
      atual = f;
    }
  }
  if (atual) saida.push(atual);
  return saida;
}

// ---------- permissões opcionais (IA) ----------
async function permissoesConcedidas() {
  return chrome.permissions.getAll().then((p) => p.origins || []);
}

async function ouvirUltimaResposta(tabId) {
  const tab = await chrome.tabs.get(tabId);
  // Sem permissão para o site, o Chrome não mostra a URL da aba.
  const origem = tab.url ? `${new URL(tab.url).origin}/*` : '';
  if (!SITES_IA.includes(origem)) {
    throw new Error('abra a conversa no ChatGPT, Claude ou Gemini e libere o site neste painel');
  }
  await garantirScript(tabId);
  const r = await chrome.tabs.sendMessage(tabId, { acao: 'ultimaResposta' });
  if (!r || r.erro) throw new Error(r?.erro || 'não achei a última resposta');
  if (r.texto.length > MAX_TEXTO) throw new Error('resposta grande demais');
  const frases = frasesComIntervalo(r.texto).map((f) => [f.inicio, f.fim]);
  if (frases.length === 0) throw new Error('a resposta está vazia');
  await parar();
  await guardarTexto({ base: r.texto, frases });
  await salvarEstado({
    rodando: true, pausado: false, erro: '', tabId, chave: null, modo: 'ultima',
    titulo: 'Última resposta', fonte: 'ia', i: 0, n: frases.length,
  });
  await tocarAtual();
  return { estado: await lerEstado() };
}
