import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { criarServidorFalso } from './servidor-falso.js';
import { parear, vozes, falar, saude, MAX_CARACTERES } from '../src/api.js';

let srv;
let base;
before(async () => {
  srv = criarServidorFalso({ porta: 0, codigo: '123456' });
  const porta = await srv.iniciar();
  base = `http://127.0.0.1:${porta}`;
});
after(() => srv.parar());

test('saúde responde sem token', async () => {
  const s = await saude(base);
  assert.equal(s.app, 'lalia');
});

test('pareamento com código errado dá erro 403', async () => {
  await assert.rejects(parear('000000', base), (e) => e.status === 403);
});

test('pareamento com código certo dá token; sem token dá 401', async () => {
  const token = await parear('123456', base);
  assert.ok(token.length > 10);
  await assert.rejects(vozes('', base), (e) => e.status === 401);
  const lista = await vozes(token, base);
  assert.equal(lista[0].id, 'padrao');
});

test('fala devolve WAV válido com o token', async () => {
  const token = await parear('123456', base);
  const wav = new Uint8Array(await falar({ token, texto: 'Olá.', voz: 'padrao', velocidade: 1 }, base));
  assert.equal(String.fromCharCode(...wav.subarray(0, 4)), 'RIFF');
});

test('texto acima do limite é recusado antes de enviar', async () => {
  await assert.rejects(falar({ token: 'x', texto: 'a'.repeat(MAX_CARACTERES + 1) }, base), /2000/);
});

test('servidor recusa Origin que não é de extensão (cabeçalho falso de página)', async () => {
  const token = await parear('123456', base);
  const r = await fetch(`${base}/v1/audio/voices`, {
    headers: { Authorization: `Bearer ${token}`, Origin: 'https://exemplo.com' },
  });
  assert.equal(r.status, 403);
});

test('resposta não tem cabeçalho CORS (a extensão depende de host_permissions)', async () => {
  const token = await parear('123456', base);
  const r = await fetch(`${base}/v1/audio/voices`, {
    headers: { Authorization: `Bearer ${token}`, Origin: 'chrome-extension://abc' },
  });
  assert.equal(r.headers.get('access-control-allow-origin'), null);
});

test('erros do app viram mensagens em português', async () => {
  await assert.rejects(vozes('token-falso', base), (e) => e.status === 401 && /pareie de novo/.test(e.message));
  await assert.rejects(saude('http://127.0.0.1:1'), (e) => /não respondeu/.test(e.message));
});
