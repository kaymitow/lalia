// Transforma um DOM (ou um DOM falso nos testes) numa árvore de dados simples.
// Nada de HTML de origem passa adiante: a saída só tem tags da lista permitida, sem atributos.
// Quem renderiza usa createElement e textContent.
const DESCARTAR = new Set([
  'script', 'style', 'iframe', 'object', 'embed', 'link', 'meta', 'noscript',
  'svg', 'template', 'img', 'video', 'audio', 'canvas', 'form', 'input', 'button', 'select', 'textarea',
]);
const PERMITIDAS = new Set([
  'p', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'ul', 'ol', 'li', 'blockquote', 'pre', 'code',
  'em', 'strong', 'i', 'b', 'br', 'a', 'div', 'section', 'article', 'span',
]);
const BLOCOS_EXTRA = new Set([
  'table', 'thead', 'tbody', 'tfoot', 'tr', 'td', 'th', 'dl', 'dt', 'dd', 'figure', 'main', 'header', 'footer', 'nav', 'aside', 'hr',
]);
const MAX_PROFUNDIDADE = 200;

function no(n, profundidade) {
  if (profundidade > MAX_PROFUNDIDADE) return [];
  if (n.nodeType === 3) return n.nodeValue ? [n.nodeValue] : [];
  if (n.nodeType !== 1) return [];
  const tag = String(n.tagName || '').toLowerCase();
  if (DESCARTAR.has(tag)) return [];
  // childNodes do DOM é NodeList (não tem flatMap): converte antes.
  const filhos = Array.from(n.childNodes || []).flatMap((c) => no(c, profundidade + 1));
  // Desconhecida: fica só o conteúdo, sem a casca. Estruturas de bloco viram div, para não colar texto.
  if (!PERMITIDAS.has(tag)) return BLOCOS_EXTRA.has(tag) ? [{ t: 'div', c: filhos }] : filhos;
  if (tag === 'br') return [{ t: 'br' }];
  return [{ t: tag, c: filhos }];
}

// Raiz de entrada: um elemento. Devolve uma lista de blocos.
export function higienizar(raiz) {
  return no(raiz, 0);
}

// Texto simples de uma árvore higienizada (para ler em voz alta).
export function textoDe(arvore) {
  const partes = [];
  // Blocos ganham quebra antes e depois; elementos de linha (em, a, span...) não.
  const BLOCOS = new Set(['p', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'ul', 'ol', 'li', 'blockquote', 'pre', 'div', 'section', 'article']);
  const andar = (nos) => {
    for (const n of nos) {
      if (typeof n === 'string') partes.push(n);
      else if (n.t === 'br') partes.push('\n');
      else if (BLOCOS.has(n.t)) {
        partes.push('\n');
        andar(n.c);
        partes.push('\n');
      } else andar(n.c);
    }
  };
  andar(arvore);
  return partes.join('').replace(/[ \t]+/g, ' ').replace(/ *\n */g, '\n').replace(/\n+/g, '\n').trim();
}
