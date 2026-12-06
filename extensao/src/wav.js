// Junta arquivos WAV PCM (mesmo formato) numa só. Percorre os chunks RIFF;
// não assume cabeçalho de 44 bytes.
const texto = (b, o, n) => String.fromCharCode(...b.subarray(o, o + n));

function lerChunks(bytes) {
  if (bytes.length < 12 || texto(bytes, 0, 4) !== 'RIFF' || texto(bytes, 8, 4) !== 'WAVE') {
    throw new Error('não é WAV');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const chunks = {};
  let o = 12;
  while (o + 8 <= bytes.length) {
    const id = texto(bytes, o, 4).trimEnd(); // 'fmt ' vira 'fmt'
    const tam = view.getUint32(o + 4, true);
    const ini = o + 8;
    const fim = Math.min(ini + tam, bytes.length);
    if (!(id in chunks)) chunks[id] = { ini, fim };
    o = ini + tam + (tam % 2);
  }
  if (!chunks.fmt || !chunks.data) throw new Error('WAV sem fmt ou data');
  const fmt = new DataView(bytes.buffer, bytes.byteOffset + chunks.fmt.ini, chunks.fmt.fim - chunks.fmt.ini);
  const formato = {
    audioFormat: fmt.getUint16(0, true),
    canais: fmt.getUint16(2, true),
    taxa: fmt.getUint32(4, true),
    bits: fmt.getUint16(14, true),
  };
  return { formato, dados: bytes.subarray(chunks.data.ini, chunks.data.fim) };
}

export function juntarWav(arquivos) {
  if (arquivos.length === 0) throw new Error('nada para juntar');
  const partes = arquivos.map((a) => lerChunks(a));
  const ref = partes[0].formato;
  for (const { formato: f } of partes) {
    if (f.audioFormat !== ref.audioFormat || f.canais !== ref.canais || f.taxa !== ref.taxa || f.bits !== ref.bits) {
      throw new Error('formatos de WAV diferentes');
    }
  }
  const total = partes.reduce((s, p) => s + p.dados.length, 0);
  const out = new Uint8Array(44 + total);
  const v = new DataView(out.buffer);
  const escrever = (o, s) => [...s].forEach((c, i) => {
    out[o + i] = c.charCodeAt(0);
  });
  escrever(0, 'RIFF');
  v.setUint32(4, 36 + total, true);
  escrever(8, 'WAVE');
  escrever(12, 'fmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, ref.audioFormat, true);
  v.setUint16(22, ref.canais, true);
  v.setUint32(24, ref.taxa, true);
  v.setUint32(28, (ref.taxa * ref.canais * ref.bits) / 8, true);
  v.setUint16(32, (ref.canais * ref.bits) / 8, true);
  v.setUint16(34, ref.bits, true);
  escrever(36, 'data');
  v.setUint32(40, total, true);
  let o = 44;
  for (const p of partes) {
    out.set(p.dados, o);
    o += p.dados.length;
  }
  return out;
}
