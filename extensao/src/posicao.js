// Posição de leitura por página. A chave é o SHA-256 da URL sem fragmento,
// para não guardar a URL em texto puro. Máximo de 200 entradas (sai a mais antiga).
export const LIMITE_POSICOES = 200;

export async function chavePagina(url) {
  const u = new URL(url);
  u.hash = '';
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(u.href));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, '0')).join('');
}

// mapa: { chave: { i, t } } (i = índice da frase, t = carimbo de tempo). Devolve um mapa novo.
export function guardarPosicao(mapa, chave, indice, agora = Date.now()) {
  const novo = { ...mapa, [chave]: { i: indice, t: agora } };
  const entradas = Object.entries(novo).sort((a, b) => b[1].t - a[1].t);
  return Object.fromEntries(entradas.slice(0, LIMITE_POSICOES));
}

export function lerPosicao(mapa, chave) {
  const e = mapa?.[chave];
  return e && Number.isInteger(e.i) && e.i >= 0 ? e.i : 0;
}
