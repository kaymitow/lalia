import { test } from 'node:test';
import assert from 'node:assert/strict';
import { resumir, fila, encaixar, MAX_RESUMO, MAX_CORPO_BYTES, MAX_FILA } from '../src/api.js';

const BASE = 'http://127.0.0.1:47825';
const enc = new TextEncoder();

// Fetch falso: guarda os pedidos e responde com o status e o JSON dados (ou rejeita, se `corpo` for Error).
function falso(status, corpo) {
  const chamadas = [];
  const f = async (url, opcoes) => {
    chamadas.push({ url, opcoes });
    if (corpo instanceof Error) throw corpo;
    return new Response(JSON.stringify(corpo), { status, headers: { 'Content-Type': 'application/json' } });
  };
  return { f, chamadas };
}

test('resumir manda POST com Bearer, corpo JSON e prazo, e devolve o resumo', async () => {
  const { f, chamadas } = falso(200, { resumo: 'Um resumo.' });
  const r = await resumir({ token: 'tok', texto: 'Texto longo.' }, BASE, f);
  assert.equal(r, 'Um resumo.');
  const [c] = chamadas;
  assert.equal(c.url, `${BASE}/v1/resumir`);
  assert.equal(c.opcoes.method, 'POST');
  assert.equal(c.opcoes.headers.Authorization, 'Bearer tok');
  assert.equal(c.opcoes.headers['Content-Type'], 'application/json');
  assert.deepEqual(JSON.parse(c.opcoes.body), { texto: 'Texto longo.' });
  assert.equal(c.opcoes.redirect, 'error');
  assert.equal(c.opcoes.credentials, 'omit');
  if (typeof AbortSignal.timeout === 'function') assert.ok(c.opcoes.signal instanceof AbortSignal);
});

test('resumir 503 vira mensagem que explica o motivo', async () => {
  const { f } = falso(503, { erro: 'x' });
  await assert.rejects(resumir({ token: 't', texto: 'Oi' }, BASE, f), (e) => {
    return e.status === 503 && /não conseguiu resumir/.test(e.message) && /curto demais/.test(e.message);
  });
});

test('resumir recusa texto vazio e acima de 12.000 caracteres sem enviar nada', async () => {
  const { f, chamadas } = falso(200, { resumo: 'x' });
  await assert.rejects(resumir({ token: 't', texto: '   ' }, BASE, f), /nada para resumir/);
  await assert.rejects(resumir({ token: 't', texto: 'a'.repeat(MAX_RESUMO + 1) }, BASE, f), /12\.000/);
  assert.equal(chamadas.length, 0);
});

test('resumir aceita exatamente 12.000 caracteres, contando caracteres e não bytes', async () => {
  const { f, chamadas } = falso(200, { resumo: 'ok' });
  await resumir({ token: 't', texto: 'é'.repeat(MAX_RESUMO) }, BASE, f);
  assert.equal(chamadas.length, 1);
});

test('resposta de resumo sem texto é erro, não resumo vazio', async () => {
  const { f } = falso(200, { resumo: '  ' });
  await assert.rejects(resumir({ token: 't', texto: 'Oi' }, BASE, f), /resposta de resumo inválida/);
});

test('fila manda POST com título, texto e url, e devolve a resposta do app', async () => {
  const { f, chamadas } = falso(200, { ok: true, id: 7 });
  const r = await fila({ token: 'tok', titulo: 'Artigo', texto: 'Corpo do artigo.', url: 'https://ex.com/a' }, BASE, f);
  assert.deepEqual(r, { ok: true, id: 7, cortado: false });
  const [c] = chamadas;
  assert.equal(c.url, `${BASE}/v1/fila`);
  assert.equal(c.opcoes.method, 'POST');
  assert.equal(c.opcoes.headers.Authorization, 'Bearer tok');
  assert.deepEqual(JSON.parse(c.opcoes.body), { titulo: 'Artigo', texto: 'Corpo do artigo.', url: 'https://ex.com/a' });
});

test('fila sem título usa um padrão e sem url não manda a chave', async () => {
  const { f, chamadas } = falso(200, {});
  await fila({ token: 't', texto: 'Oi' }, BASE, f);
  const corpo = JSON.parse(chamadas[0].opcoes.body);
  assert.equal(corpo.titulo, 'Sem título');
  assert.equal('url' in corpo, false);
});

test('fila 404 (app antigo sem a rota) diz para atualizar a Lalia', async () => {
  const { f } = falso(404, { erro: 'rota desconhecida' });
  await assert.rejects(fila({ token: 't', texto: 'Oi' }, BASE, f), (e) => e.status === 404 && /atualize a Lalia/.test(e.message));
});

test('fila 401 e 413 têm mensagem em português', async () => {
  await assert.rejects(fila({ token: 't', texto: 'Oi' }, BASE, falso(401, {}).f), (e) => e.status === 401 && /pareie de novo/.test(e.message));
  await assert.rejects(fila({ token: 't', texto: 'Oi' }, BASE, falso(413, {}).f), (e) => e.status === 413 && /longo demais/.test(e.message));
});

test('sem resposta do app (conexão recusada), a mensagem diz para conferir se ele está aberto', async () => {
  await assert.rejects(resumir({ token: 't', texto: 'Oi' }, BASE, falso(0, new TypeError('fetch failed')).f), /não respondeu/);
  await assert.rejects(fila({ token: 't', texto: 'Oi' }, BASE, falso(0, new TypeError('fetch failed')).f), /não respondeu/);
});

test('fila recusa texto vazio sem enviar', async () => {
  const { f, chamadas } = falso(200, {});
  await assert.rejects(fila({ token: 't', texto: '' }, BASE, f), /nada para ouvir depois/);
  assert.equal(chamadas.length, 0);
});

test('encaixar não corta texto que já cabe', () => {
  const r = encaixar({ titulo: 'T', texto: 'Curto.', url: 'u' });
  assert.deepEqual(r, { titulo: 'T', texto: 'Curto.', url: 'u', cortado: false });
});

test('encaixar corta texto grande em caracteres inteiros e dentro do limite em bytes', () => {
  const texto = 'é'.repeat(40_000); // 80.000 bytes em UTF-8: com limite de 60.000, não cabe
  const r = encaixar({ titulo: 'T', texto, url: 'https://ex.com' }, 60_000);
  assert.equal(r.cortado, true);
  assert.ok(texto.startsWith(r.texto));
  assert.ok(r.texto.length > 0);
  assert.equal(Array.from(r.texto).join(''), r.texto);
  const bytes = enc.encode(JSON.stringify({ titulo: r.titulo, texto: r.texto, url: r.url })).length;
  assert.ok(bytes <= 60_000, `bytes=${bytes}`);
  // Não é um corte exagerado: chega perto do limite.
  assert.ok(bytes > 60_000 - 10, `bytes=${bytes}`);
});

test('encaixar deixa passar um artigo de 80 KB e corta acima de 100.000 caracteres, como o app', () => {
  const artigo = 'é'.repeat(40_000);
  assert.equal(encaixar({ titulo: 'T', texto: artigo }).cortado, false);
  const r = encaixar({ titulo: 'T', texto: 'ab'.repeat(MAX_FILA) });
  assert.equal(r.cortado, true);
  assert.equal(Array.from(r.texto).length, MAX_FILA);
  assert.ok(enc.encode(JSON.stringify(r)).length <= MAX_CORPO_BYTES);
});

test('fila só manda endereço http(s)', async () => {
  const { f, chamadas } = falso(200, {});
  await fila({ token: 't', texto: 'Oi', url: 'file:///C:/Users/x/doc.pdf' }, BASE, f);
  assert.equal('url' in JSON.parse(chamadas[0].opcoes.body), false);
});

test('fila 403 diz que o Ouvir depois está desligado no app', async () => {
  await assert.rejects(
    fila({ token: 't', texto: 'Oi' }, BASE, falso(403, {}).f),
    (e) => e.status === 403 && /desligado no app/.test(e.message),
  );
});

test('fila avisa quando o texto foi cortado', async () => {
  const { f, chamadas } = falso(200, { ok: true });
  const r = await fila({ token: 't', texto: 'ab'.repeat(MAX_FILA), titulo: 'Longo' }, BASE, f);
  assert.equal(r.cortado, true);
  assert.ok(enc.encode(chamadas[0].opcoes.body).length <= MAX_CORPO_BYTES + 200);
});
