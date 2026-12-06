// Divide texto em frases para a voz. Usa Intl.Segmenter (pt-BR).
// Devolve posições no texto original (inicio/fim em unidades UTF-16), para destacar na página.
const ABREVIACOES = new Set([
  'sr', 'sra', 'srta', 'dr', 'dra', 'prof', 'profa', 'p', 'pág', 'pag', 'nº', 'n',
  'art', 'cf', 'jr', 'st', 'aprox', 'ex', 'vs', 'min', 'máx', 'mín', 'séc', 'cap',
]);

const MAX_PADRAO = 2000;
const ESPACO = /\s/;

function terminaEmAbreviacao(texto, inicio, fim) {
  const m = /([\p{L}º]+)\.$/u.exec(texto.slice(inicio, fim));
  return m !== null && ABREVIACOES.has(m[1].toLowerCase());
}

function aparar(texto, ini, fim) {
  let a = ini;
  let b = fim;
  while (a < b && ESPACO.test(texto[a])) a++;
  while (b > a && ESPACO.test(texto[b - 1])) b--;
  return [a, b];
}

// Corta [ini, fim) em pedaços de até max pontos de código, sem partir par substituto.
function cortar(texto, ini, fim, max) {
  const pos = [];
  let k = ini;
  for (const ch of texto.slice(ini, fim)) {
    pos.push(k);
    k += ch.length;
  }
  pos.push(fim);
  const total = pos.length - 1;
  const saida = [];
  let j = 0;
  while (j < total) {
    let e = Math.min(j + max, total);
    if (e < total) {
      for (let q = e; q > j; q--) {
        if (ESPACO.test(texto[pos[q - 1]])) {
          e = q;
          break;
        }
      }
    }
    const [a, b] = aparar(texto, pos[j], pos[e]);
    if (b > a) saida.push([a, b]);
    j = e;
  }
  return saida;
}

// Troca referências [1] e URLs por espaços de mesmo tamanho: o segmentador não quebra
// no meio delas e os índices continuam valendo para o texto original.
function mascarar(texto) {
  return texto
    .replace(/\[\d{1,3}\]/g, (m) => ' '.repeat(m.length))
    .replace(/https?:\/\/[^\s<>"]*[^\s<>".,;:!?)]/gi, (m) => ' '.repeat(m.length));
}

export function frasesComIntervalo(original, max = MAX_PADRAO) {
  if (!original || !original.trim()) return [];
  const texto = mascarar(original);
  const seg = new Intl.Segmenter('pt-BR', { granularity: 'sentence' });
  const juntas = [];
  for (const s of seg.segment(texto)) {
    const [a, b] = aparar(texto, s.index, s.index + s.segment.length);
    if (b <= a) continue;
    const ultima = juntas[juntas.length - 1];
    if (ultima && terminaEmAbreviacao(texto, ultima[0], ultima[1])) {
      ultima[1] = b;
    } else {
      juntas.push([a, b]);
    }
  }
  const resultado = [];
  for (const [a, b] of juntas) {
    for (const [x, y] of cortar(texto, a, b, max)) resultado.push({ texto: original.slice(x, y), inicio: x, fim: y });
  }
  return resultado;
}

export function frases(texto, max = MAX_PADRAO) {
  return frasesComIntervalo(texto, max).map((f) => f.texto);
}
