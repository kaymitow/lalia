// Tradução de inglês para português, frase por frase. Lógica pura: sem chrome.* e sem DOM.
// A Translator API não existe em service worker, então quem chama é o painel (uma janela).
// Índices: a frase i do texto original é traduzida para a posição i; o destaque fica no original.

const INGLES = new Set([
  'the', 'and', 'is', 'are', 'was', 'were', 'of', 'to', 'in', 'that', 'it', 'with', 'for', 'on',
  'this', 'you', 'not', 'be', 'have', 'by', 'from', 'at', 'or', 'an', 'they', 'we', 'but', 'which',
  'their', 'has', 'had', 'will', 'would', 'there', 'what', 'when', 'who',
]);
// "a", "as" e "do" saem de propósito: são palavras comuns do inglês também.
const PORTUGUES = new Set([
  'de', 'que', 'e', 'o', 'os', 'da', 'dos', 'das', 'em', 'um', 'uma', 'para',
  'com', 'não', 'é', 'por', 'se', 'mais', 'como', 'mas', 'foi', 'ao', 'ele', 'ela', 'isso', 'ser', 'são',
]);

// Heurística: conta palavras muito comuns de cada idioma. Sem palavra de inglês suficiente, não é inglês.
export function ehIngles(texto) {
  let en = 0;
  let pt = 0;
  for (const p of (texto || '').toLowerCase().match(/\p{L}+/gu) || []) {
    if (INGLES.has(p)) en++;
    else if (PORTUGUES.has(p)) pt++;
  }
  return en >= 3 && en > pt * 2;
}

// Usa a Language Detector API quando o Chrome tem o modelo pronto (sem baixar nada); senão, a heurística.
export async function detectarIngles(texto, api = globalThis) {
  const LD = api.LanguageDetector;
  if (LD) {
    try {
      if ((await LD.availability()) === 'available') {
        const detector = await LD.create();
        const top = (await detector.detect(texto))?.[0];
        if (top) return top.detectedLanguage === 'en' && top.confidence >= 0.5;
      }
    } catch {
      // Sem detector agora: cai na heurística.
    }
  }
  return ehIngles(texto);
}

export const INDISPONIVEL = 'Tradução indisponível neste Chrome';

// Prepara a Translator API (en -> pt). Se o modelo precisa ser baixado, só funciona com um clique do usuário
// (ativação transitória), por isso quem chama deve iniciar daqui dentro de um clique.
export async function prepararTradutor(api = globalThis, aoProgresso = () => {}) {
  const T = api.Translator;
  if (!T) throw new Error(INDISPONIVEL);
  const par = { sourceLanguage: 'en', targetLanguage: 'pt' };
  const disponibilidade = await T.availability(par);
  if (disponibilidade === 'unavailable') throw new Error(INDISPONIVEL);
  const tradutor = await T.create({
    ...par,
    monitor(m) {
      m.addEventListener('downloadprogress', (e) => aoProgresso(Math.round(e.loaded * 100)));
    },
  });
  return { traduzir: (texto) => tradutor.translate(texto) };
}

// Cache por página: (chave da página, texto original da frase) -> promessa da tradução.
// A chave é o texto, não o índice: o índice depende de onde a leitura começou (seleção, "a partir daqui").
// Guardar a promessa evita traduzir duas vezes a mesma frase pedida ao mesmo tempo.
export function criarCache() {
  const mapa = new Map();
  const chaveDe = (chave, texto) => JSON.stringify([chave, texto]);
  return {
    obter: (chave, texto) => mapa.get(chaveDe(chave, texto)),
    guardar: (chave, texto, promessa) => mapa.set(chaveDe(chave, texto), promessa),
    apagar: (chave, texto) => mapa.delete(chaveDe(chave, texto)),
    get tamanho() {
      return mapa.size;
    },
  };
}

// Traduz uma frase. Frase vazia vira vazia. Erro não fica no cache: a próxima tentativa refaz.
export function traduzirFrase(chave, texto, cache, traduzir) {
  const feita = cache.obter(chave, texto);
  if (feita) return feita;
  const promessa = Promise.resolve().then(() => (texto.trim() ? traduzir(texto) : ''));
  cache.guardar(chave, texto, promessa);
  promessa.catch(() => cache.apagar(chave, texto));
  return promessa;
}
