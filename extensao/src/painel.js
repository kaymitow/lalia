// Painel lateral. Fala só com o service worker por mensagens. Nunca recebe o token.
import { detectarIngles, prepararTradutor, criarCache, traduzirFrase, INDISPONIVEL } from './traducao.js';
import { idiomaDaUi, t } from './textos.js';

const $ = (id) => document.getElementById(id);
const CONCEDER = { chatgpt: 'https://chatgpt.com/*', claude: 'https://claude.ai/*', gemini: 'https://gemini.google.com/*' };
const ORIGEM_APP = 'http://127.0.0.1:47825/*';

let estado = null;
let ultimoErro;

function enviar(msg) {
  return chrome.runtime.sendMessage(msg).then((r) => {
    if (!r?.ok) throw new Error(r?.erro || 'falhou');
    return r;
  });
}

async function abaAtual() {
  const [aba] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!aba?.id) throw new Error('não achei a aba');
  return aba.id;
}

// Só escreve se mudou: leitores de tela repetem a região viva a cada escrita.
function mostrar(id, texto) {
  if ($(id).textContent !== texto) $(id).textContent = texto;
}

// O progresso muda a cada frase e não é anunciado (concorreria com a voz); avisos e erros são.
function desenhar(e) {
  estado = e;
  mostrar('progresso', e.rodando ? `${e.titulo || 'Lendo'}: frase ${Math.min(e.i + 1, e.n)} de ${e.n}${e.pausado ? ' (pausado)' : ''}` : 'Nada sendo lido.');
  // Erro do service worker só substitui a mensagem quando muda (não apaga "WAV pronto" a cada 1,5 s).
  if (e.erro !== ultimoErro) {
    ultimoErro = e.erro;
    mostrar('estado', e.erro || '');
  }
  mostrar('tocar', e.rodando && !e.pausado ? 'Pausar' : 'Tocar');
  // Não puxa o controle enquanto a pessoa arrasta.
  if (document.activeElement !== $('velocidade')) $('velocidade').value = String(e.velocidade ?? 1);
  mostrar('vel-valor', `${Number(e.velocidade ?? 1)}x`);
  const voz = e.motor === 'local' ? `app:${e.voz}` : e.voz || '';
  if (document.activeElement !== $('voz') && [...$('voz').options].some((o) => o.value === voz)) $('voz').value = voz;
  if (e.fonte === 'pagina' && e.chave) inglesNaPagina(e);
  atualizarBotaoTraducao();
}

// ---------- tradução (opt-in, ver src/traducao.js) ----------
const cacheTraducao = criarCache();
const inglesPorPagina = new Map(); // chave da página -> a página parece inglês?
let tradutorPromessa = null;
let ligada = false;

function mostrarTraducao(texto) {
  mostrar('traducao-estado', texto);
}

// Mensagens da tradução são pt (o service worker mostra o erro em pt).
function motivoTraducao(err, idioma = idiomaDaUi()) {
  return err?.message === INDISPONIVEL ? t('traducao.indisponivel', {}, idioma) : t('traducao.baixeAntes', {}, idioma);
}

// Cria o tradutor uma vez. O download do modelo só começa com um clique (ativação do usuário).
function garantirTradutor() {
  tradutorPromessa ??= prepararTradutor(globalThis, (n) => mostrarTraducao(t('traducao.baixando', { n })))
    .then((tr) => {
      mostrarTraducao(t('traducao.pronta'));
      return tr;
    })
    .catch((err) => {
      tradutorPromessa = null;
      throw err;
    });
  return tradutorPromessa;
}

// Pedido do service worker: traduz a frase (ou usa o cache). Sem clique, só usa modelo já baixado.
chrome.runtime.onMessage.addListener((msg, sender, responder) => {
  if (msg?.acao !== 'traduzirFrase' || sender.id !== chrome.runtime.id || sender.tab) return false;
  traduzirNoPainel(msg).then(
    (texto) => responder({ ok: true, texto }),
    (err) => responder({ ok: false, erro: motivoTraducao(err, 'pt') }),
  );
  return true;
});

function traduzirNoPainel({ chave, texto }) {
  return traduzirFrase(String(chave), String(texto), cacheTraducao, async (s) => (await garantirTradutor()).traduzir(s));
}

// Detector do Chrome (se houver) decide uma vez por página; enquanto não responde, vale a heurística do worker.
function inglesNaPagina(e) {
  if (!inglesPorPagina.has(e.chave)) {
    inglesPorPagina.set(e.chave, e.ingles === true);
    detectarIngles(e.amostra || '')
      .then((v) => {
        inglesPorPagina.set(e.chave, v);
        atualizarBotaoTraducao();
      })
      .catch(() => {});
  }
  return inglesPorPagina.get(e.chave);
}

function atualizarBotaoTraducao() {
  const e = estado;
  const oferecer = ligada && !!e && e.fonte === 'pagina' && !e.traduzir && inglesPorPagina.get(e.chave) === true;
  $('ler-pt').hidden = !oferecer;
}

async function lerEmPortugues() {
  // Clique do usuário: é aqui que o Chrome deixa baixar o modelo da tradução.
  try {
    await garantirTradutor();
  } catch (err) {
    return mostrarTraducao(motivoTraducao(err));
  }
  if (estado?.rodando) return acao({ acao: 'traduzir', valor: true });
  return iniciar('pagina', true);
}

async function acao(msg) {
  try {
    const r = await enviar(msg);
    if (r.estado) desenhar(r.estado);
    return r;
  } catch (err) {
    mostrar('estado', err.message);
    return null;
  }
}

async function iniciar(modo, traduzir = false) {
  // Chamado por clique do usuário. Em páginas sem permissão, o Chrome recusa e mostramos o motivo.
  try {
    const tabId = await abaAtual();
    const r = await enviar({ acao: 'iniciar', tabId, modo, traduzir });
    desenhar(r.estado);
  } catch (err) {
    mostrar('estado', err.message);
  }
}

async function carregarVozes() {
  try {
    const r = await enviar({ acao: 'vozes' });
    const sel = $('voz');
    sel.length = 1; // chamado de novo depois de parear: sem repetir vozes
    for (const v of r.tts) {
      const o = document.createElement('option');
      o.value = v.id;
      o.textContent = v.nome;
      sel.appendChild(o);
    }
    for (const v of r.local) {
      const o = document.createElement('option');
      o.value = `app:${v.id}`;
      o.textContent = `App: ${v.nome}`;
      sel.appendChild(o);
    }
  } catch (err) {
    mostrar('estado-app', err.message);
  }
}

async function parear() {
  const codigo = $('codigo').value.trim();
  // Pedido de acesso ao 127.0.0.1 precisa de gesto do usuário, por isso sai daqui.
  const ok = await chrome.permissions.request({ origins: [ORIGEM_APP] }).catch(() => false);
  if (!ok) return mostrar('estado-app', 'Sem permissão para falar com o app.');
  try {
    await enviar({ acao: 'parear', codigo });
    mostrar('estado-app', 'Pareado. A voz do app está disponível.');
    await carregarVozes();
    verResumo();
  } catch (err) {
    mostrar('estado-app', err.message);
  }
}

async function permitirSite(chave) {
  const ok = await chrome.permissions.request({ origins: [CONCEDER[chave]] }).catch(() => false);
  mostrar('estado', ok ? 'Site liberado. Abra a resposta e clique em Ouvir.' : 'Permissão não concedida.');
}

async function exportar() {
  try {
    const tabId = await abaAtual();
    mostrar('estado', 'Gerando o áudio…');
    const r = await enviar({ acao: 'exportarWav', tabId });
    const bytes = Uint8Array.from(atob(r.base64), (c) => c.charCodeAt(0));
    const url = URL.createObjectURL(new Blob([bytes], { type: 'audio/wav' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = 'lalia-leitura.wav';
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
    mostrar('estado', 'WAV pronto.');
  } catch (err) {
    mostrar('estado', err.message);
  }
}

$('ler-pagina').addEventListener('click', () => iniciar('pagina'));
$('ler-selecao').addEventListener('click', () => iniciar('selecao'));
$('ler-daqui').addEventListener('click', () => iniciar('daqui'));
$('tocar').addEventListener('click', () => acao({ acao: estado?.rodando && !estado.pausado ? 'pausar' : 'tocar' }));
$('anterior').addEventListener('click', () => acao({ acao: 'anterior' }));
$('proxima').addEventListener('click', () => acao({ acao: 'proxima' }));
$('parar').addEventListener('click', () => acao({ acao: 'parar' }));
$('velocidade').addEventListener('input', (ev) => acao({ acao: 'velocidade', valor: Number(ev.target.value) }));
$('voz').addEventListener('change', (ev) => {
  const v = ev.target.value;
  const local = v.startsWith('app:');
  acao({ acao: 'voz', voz: local ? v.slice(4) : v, motor: local ? 'local' : 'tts' });
});
$('parear').addEventListener('click', parear);
$('ler-pt').addEventListener('click', lerEmPortugues);
$('traducao-ligada').addEventListener('change', (ev) => {
  ligada = ev.target.checked;
  chrome.storage.local.set({ traducaoLigada: ligada }).catch(() => {});
  acao({ acao: 'traducaoLigada', valor: ligada });
  mostrarTraducao('');
  atualizarBotaoTraducao();
});
$('exportar').addEventListener('click', exportar);
$('permitir-chatgpt').addEventListener('click', () => permitirSite('chatgpt'));
$('permitir-claude').addEventListener('click', () => permitirSite('claude'));
$('permitir-gemini').addEventListener('click', () => permitirSite('gemini'));
$('ouvir-ia').addEventListener('click', async () => {
  try {
    const tabId = await abaAtual();
    const r = await enviar({ acao: 'ouvirUltima', tabId });
    desenhar(r.estado);
  } catch (err) {
    mostrar('estado', err.message);
  }
});

// Resumo e fila dependem do app pareado e com IA: o botão de resumo só aparece quando isso vale.
async function verResumo() {
  const r = await enviar({ acao: 'disponibilidade' }).catch(() => null);
  $('resumir').hidden = !r?.disponivel;
}

$('resumir').addEventListener('click', async () => {
  mostrar('resumo-estado', 'Resumindo com a IA do app…');
  try {
    const tabId = await abaAtual();
    const r = await enviar({ acao: 'resumir', tabId });
    mostrar('resumo-estado', '');
    desenhar(r.estado);
  } catch (err) {
    mostrar('resumo-estado', err.message);
    verResumo();
  }
});

$('ouvir-depois').addEventListener('click', async () => {
  mostrar('resumo-estado', 'Enviando para a fila…');
  try {
    const tabId = await abaAtual();
    const r = await enviar({ acao: 'ouvirDepois', tabId });
    mostrar('resumo-estado', r.mensagem);
  } catch (err) {
    mostrar('resumo-estado', err.message);
  }
});

// Tema: segue o sistema; a pessoa também pode forçar pelo seletor do Chrome (prefers-color-scheme).
document.querySelectorAll('[data-t]').forEach((el) => {
  el.textContent = t(el.dataset.t);
});
chrome.storage.local
  .get('traducaoLigada')
  .then((r) => {
    ligada = r.traducaoLigada === true;
    $('traducao-ligada').checked = ligada;
    atualizarBotaoTraducao();
  })
  .catch(() => {});
acao({ acao: 'estado' });
carregarVozes();
verResumo();
setInterval(() => acao({ acao: 'estado' }), 1500);
