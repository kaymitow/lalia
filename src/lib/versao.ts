// Comparação de versões X.Y.Z (sem dependências, para testar em node).

/** Lê "1.2.3" ou "v1.2.3". Qualquer outra coisa (pré-release, lixo) vira null. */
export function lerVersao(texto: string): [number, number, number] | null {
  if (texto.length > 32) return null;
  const m = /^v?(\d{1,6})\.(\d{1,6})\.(\d{1,6})$/.exec(texto.trim());
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

/** true só se `remota` for estritamente maior que `atual`, nos três números. */
export function ehMaisNova(remota: string, atual: string): boolean {
  const r = lerVersao(remota);
  const a = lerVersao(atual);
  if (!r || !a) return false;
  for (let i = 0; i < 3; i++) {
    if (r[i] !== a[i]) return r[i] > a[i];
  }
  return false;
}
