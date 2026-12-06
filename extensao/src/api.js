// Cliente da API local do app Lalia (127.0.0.1). Só roda no service worker.
// O token nunca sai daqui: quem chama passa o token e não o recebe de volta, exceto no pareamento.
export const BASE_PADRAO = 'http://127.0.0.1:47825';
export const MAX_CARACTERES = 2000;
// Texto de /v1/resumir: o mesmo teto do app (ia_leitura corta acima disso).
export const MAX_RESUMO = 12_000;
// /v1/fila: o app aceita até 100.000 caracteres de texto e 1 MiB de corpo (fica uma folga).
export const MAX_FILA = 100_000;
export const MAX_CORPO_BYTES = 1_000_000;
// Resumir leva até 20 s no app (prazo da IA); o cliente espera um pouco mais.
const PRAZO_RESUMO_MS = 30_000;

// Mensagens em pt-BR para quem usa; o status fica em erro.status para o código decidir.
const MENSAGENS = {
  401: 'o app não reconhece esta extensão; pareie de novo',
  403: 'código errado ou vencido; confira o código no app',
  404: 'o app não tem esta função; atualize a Lalia',
  413: 'texto longo demais para o app',
  429: 'muitas tentativas; espere um pouco',
  503: 'o app não conseguiu resumir: a IA não respondeu ou o texto é curto demais',
};

// AbortSignal.timeout não existe em todos os Chromium antigos: sem ele, o pedido espera o app.
function prazo(ms) {
  return typeof AbortSignal?.timeout === 'function' ? AbortSignal.timeout(ms) : undefined;
}

async function pedido(base, caminho, { metodo = 'GET', token, corpo, prazoMs } = {}, f = fetch) {
  const cabecalhos = {};
  if (token) cabecalhos.Authorization = `Bearer ${token}`;
  if (corpo !== undefined) cabecalhos['Content-Type'] = 'application/json';
  let resp;
  try {
    resp = await f(`${base}${caminho}`, {
      method: metodo,
      headers: cabecalhos,
      body: corpo === undefined ? undefined : JSON.stringify(corpo),
      cache: 'no-store',
      credentials: 'omit',
      redirect: 'error',
      signal: prazoMs ? prazo(prazoMs) : undefined,
    });
  } catch {
    // fetch só rejeita sem resposta: app fechado, porta errada, permissão negada ou prazo estourado.
    throw new Error('o app Lalia não respondeu; confira se ele está aberto');
  }
  if (!resp.ok) {
    const erro = new Error(MENSAGENS[resp.status] || `o app respondeu com erro ${resp.status}`);
    erro.status = resp.status;
    throw erro;
  }
  return resp;
}

export async function saude(base = BASE_PADRAO, f = fetch) {
  const r = await pedido(base, '/v1/saude', {}, f);
  return r.json();
}

// Devolve o token. 403 = código errado; o app limita tentativas e tempo.
export async function parear(codigo, base = BASE_PADRAO, f = fetch) {
  const r = await pedido(base, '/v1/parear', { metodo: 'POST', corpo: { codigo: String(codigo) } }, f);
  const dados = await r.json();
  if (typeof dados.token !== 'string' || !dados.token) throw new Error('resposta de pareamento inválida');
  return dados.token;
}

export async function vozes(token, base = BASE_PADRAO, f = fetch) {
  const r = await pedido(base, '/v1/audio/voices', { token }, f);
  const dados = await r.json();
  return Array.isArray(dados.voices) ? dados.voices : [];
}

// Devolve o WAV como ArrayBuffer. Recusa texto acima do limite do app antes de enviar.
export async function falar({ token, texto, voz, velocidade }, base = BASE_PADRAO, f = fetch) {
  if (typeof texto !== 'string' || texto.length === 0) throw new Error('texto vazio');
  if (Array.from(texto).length > MAX_CARACTERES) throw new Error('texto acima de 2000 caracteres');
  const r = await pedido(
    base,
    '/v1/audio/speech',
    { metodo: 'POST', token, corpo: { input: texto, voice: voz, speed: velocidade } },
    f,
  );
  return r.arrayBuffer();
}

// Devolve o resumo feito pela IA do app. Recusa texto vazio ou acima de 12.000 caracteres antes de enviar.
export async function resumir({ token, texto }, base = BASE_PADRAO, f = fetch) {
  if (typeof texto !== 'string' || texto.trim().length === 0) throw new Error('nada para resumir');
  if (Array.from(texto).length > MAX_RESUMO) throw new Error('texto acima de 12.000 caracteres');
  const r = await pedido(base, '/v1/resumir', { metodo: 'POST', token, corpo: { texto }, prazoMs: PRAZO_RESUMO_MS }, f);
  const dados = await r.json();
  if (typeof dados.resumo !== 'string' || dados.resumo.trim().length === 0) throw new Error('resposta de resumo inválida');
  return dados.resumo;
}

// Corta o texto (por caractere) até o pedido caber em `limite` bytes UTF-8.
// Título e endereço também entram no cálculo.
export function encaixar({ titulo, texto, url }, limite = MAX_CORPO_BYTES) {
  const enc = new TextEncoder();
  const tamanho = (t) => enc.encode(JSON.stringify({ titulo, texto: t, url })).length;
  let chars = Array.from(texto);
  let cortado = chars.length > MAX_FILA;
  if (cortado) {
    chars = chars.slice(0, MAX_FILA);
    texto = chars.join('');
  }
  let fim = chars.length;
  if (tamanho(texto) > limite) {
    cortado = true;
    // Busca binária pelo maior prefixo que cabe: o tamanho cresce com o prefixo.
    let lo = 0;
    let hi = chars.length;
    while (lo < hi) {
      const meio = Math.ceil((lo + hi) / 2);
      if (tamanho(chars.slice(0, meio).join('')) <= limite) lo = meio;
      else hi = meio - 1;
    }
    fim = lo;
  }
  return { titulo, texto: chars.slice(0, fim).join(''), url, cortado };
}

// Manda um texto para a fila "Ouvir depois" do app. Devolve a resposta do app e `cortado` (true se o texto foi cortado).
export async function fila({ token, titulo, texto, url }, base = BASE_PADRAO, f = fetch) {
  if (typeof texto !== 'string' || texto.trim().length === 0) throw new Error('nada para ouvir depois');
  const enviado = encaixar({
    titulo: String(titulo || 'Sem título').slice(0, 300),
    texto,
    // O app só guarda endereço http(s); file:// e páginas internas vão sem endereço.
    url: typeof url === 'string' && /^https?:\/\//i.test(url) ? url.slice(0, 2000) : undefined,
  });
  const r = await pedido(
    base,
    '/v1/fila',
    { metodo: 'POST', token, corpo: { titulo: enviado.titulo, texto: enviado.texto, url: enviado.url } },
    f,
  ).catch((e) => {
    // 403 aqui é o "Ouvir depois" desligado no app (token e origem já passaram).
    if (e.status === 403) e.message = 'o "Ouvir depois" está desligado no app (Leitor e voz)';
    throw e;
  });
  const dados = await r.json().catch(() => ({}));
  return { ...dados, cortado: enviado.cortado };
}
