// Tira o que não deve ser lido: [1] de referência, URLs, "leia também", legendas.
// Só regex lineares (sem aninhamento), para texto de página hostil.
const LEIA_TAMBEM = /^\s*leia\s+tamb[ée]m\b/i;
const LEGENDA = /^\s*(legenda|foto|cr[ée]dito|imagem)\s*:/i;

export function limpar(texto) {
  return texto
    .split(/\r?\n/)
    .filter((linha) => !LEIA_TAMBEM.test(linha) && !LEGENDA.test(linha))
    .join('\n')
    .replace(/\[\d{1,3}\]/g, '')
    .replace(/https?:\/\/[^\s<>"]*[^\s<>".,;:!?)]/gi, '')
    .replace(/[ \t ]+/g, ' ')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}
