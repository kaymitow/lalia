import { test } from 'node:test';
import assert from 'node:assert/strict';
import { frases, frasesComIntervalo } from '../src/frases.js';
import { limpar } from '../src/limpeza.js';
import { chavePagina, guardarPosicao, lerPosicao, LIMITE_POSICOES } from '../src/posicao.js';
import { higienizar, textoDe } from '../src/higienizar.js';
import { juntarWav } from '../src/wav.js';

// ---------- frases ----------
test('frases separa frases comuns', () => {
  assert.deepEqual(frases('Oi tudo bem? Sim. Vamos lá!'), ['Oi tudo bem?', 'Sim.', 'Vamos lá!']);
});

test('frases não quebra em abreviações comuns', () => {
  assert.deepEqual(frases('Falei com a Dra. Ana ontem. Ela disse sim.'), [
    'Falei com a Dra. Ana ontem.',
    'Ela disse sim.',
  ]);
  assert.equal(frases('Veja a pág. 10 do livro.').length, 1);
});

test('frases não corta no meio de referência [1] nem de URL', () => {
  assert.deepEqual(frases('O Brasil tem um dado importante.[1] Veja isto.'), [
    'O Brasil tem um dado importante.',
    'Veja isto.',
  ]);
  assert.deepEqual(frases('Veja https://exemplo.com/a. Depois sim.'), ['Veja https://exemplo.com/a.', 'Depois sim.']);
});

test('frasesComIntervalo: cada texto é a fatia exata do original', () => {
  const t = 'Olá, mundo. Ação é “ação”! Fim.';
  for (const f of frasesComIntervalo(t)) assert.equal(t.slice(f.inicio, f.fim), f.texto);
});

test('frases mantém "etc." como fim de frase', () => {
  assert.deepEqual(frases('Comprei pão, leite etc. Depois saí.'), [
    'Comprei pão, leite etc.',
    'Depois saí.',
  ]);
});

test('frases corta trecho longo em pedaços e sem quebrar par substituto', () => {
  const longo = '😀'.repeat(30) + ' ' + 'a'.repeat(30);
  const r = frases(longo, 20);
  assert.ok(r.length >= 2);
  for (const p of r) assert.ok(Array.from(p).length <= 20);
  assert.equal(r.join(' ').replace(/\s+/g, ''), longo.replace(/\s+/g, ''));
});

test('frases aceita texto vazio ou só espaços', () => {
  assert.deepEqual(frases(''), []);
  assert.deepEqual(frases('   \n '), []);
});

// ---------- limpeza ----------
test('limpar tira referências [1] e URLs', () => {
  assert.equal(limpar('Dado importante[12] segundo o IBGE.'), 'Dado importante segundo o IBGE.');
  assert.equal(limpar('Veja https://exemplo.com/x?y=1 agora.'), 'Veja agora.');
});

test('limpar tira linha de "leia também" e legenda', () => {
  const t = 'Texto principal.\nLeia também: Outra matéria\nFoto: Fulano/Agência\nMais texto.';
  assert.equal(limpar(t), 'Texto principal.\nMais texto.');
});

test('limpar preserva o que não deve mudar', () => {
  for (const s of ['[sic] escrito assim', 'Node.js e e-mail', 'R$ 1.000,00', 'art. 5º da lei']) {
    assert.equal(limpar(s), s);
  }
});

// ---------- posição ----------
test('chavePagina ignora fragmento e não expõe a URL', async () => {
  const a = await chavePagina('https://ex.com/a#topo');
  const b = await chavePagina('https://ex.com/a#outro');
  assert.equal(a, b);
  assert.match(a, /^[0-9a-f]{64}$/);
  assert.ok(!a.includes('ex.com'));
});

test('guardarPosicao e lerPosicao', () => {
  let m = guardarPosicao({}, 'k', 7, 1000);
  assert.equal(lerPosicao(m, 'k'), 7);
  assert.equal(lerPosicao(m, 'outra'), 0);
  assert.equal(lerPosicao(null, 'k'), 0);
});

test('guardarPosicao mantém no máximo 200 e remove a mais antiga', () => {
  let m = {};
  for (let i = 0; i < LIMITE_POSICOES + 5; i++) m = guardarPosicao(m, 'c' + i, i, i);
  assert.equal(Object.keys(m).length, LIMITE_POSICOES);
  assert.equal(m.c0, undefined); // a mais antiga saiu
  assert.equal(lerPosicao(m, 'c' + (LIMITE_POSICOES + 4)), LIMITE_POSICOES + 4);
});

// ---------- higienização (DOM falso) ----------
const t = (v) => ({ nodeType: 3, nodeValue: v });
const e = (tagName, childNodes = [], attributes = {}) => ({ nodeType: 1, tagName, childNodes, attributes });

test('higienizar descarta script, style, iframe e on*', () => {
  const raiz = e('div', [
    e('p', [t('oi ')]),
    e('script', [t('alert(1)')]),
    e('style', [t('x{}')]),
    e('iframe', []),
    e('p', [t('fim')], { onclick: 'x()' }),
  ]);
  const arvore = higienizar(raiz);
  assert.equal(textoDe(arvore), 'oi\nfim');
  assert.ok(!JSON.stringify(arvore).includes('alert'));
  assert.ok(!JSON.stringify(arvore).includes('onclick'));
});

test('higienizar não passa atributos (href, src) nem tags fora da lista', () => {
  const raiz = e('div', [e('a', [t('link')], { href: 'https://x.com' }), e('img', [], { src: 'x.png' }), e('table', [t('célula')])]);
  const arvore = higienizar(raiz);
  const s = JSON.stringify(arvore);
  assert.ok(!s.includes('href'));
  assert.ok(!s.includes('src'));
  assert.ok(!s.includes('table'));
  assert.equal(textoDe(arvore), 'link\ncélula');
});

test('higienizar aceita childNodes em NodeList (iterável, sem flatMap)', () => {
  const lista = new Set([t('a'), e('p', [t('c')])]); // iterável que não é array
  const raiz = { nodeType: 1, tagName: 'DIV', childNodes: lista };
  assert.equal(textoDe(higienizar(raiz)), 'a\nc');
});

test('higienizar corta árvore muito funda sem estourar a pilha', () => {
  let n = t('fundo');
  for (let i = 0; i < 1000; i++) n = e('div', [n]);
  assert.doesNotThrow(() => higienizar(n));
});

// ---------- WAV ----------
function wav({ dados, extra = false, bits = 16, taxa = 22050, canais = 1 }) {
  const listChunk = extra ? [0x4c, 0x49, 0x53, 0x54, 3, 0, 0, 0, 1, 2, 3, 0] : []; // LIST com 3 bytes + pad
  const dataBytes = dados;
  const fmt = new Uint8Array(24);
  const v = new DataView(fmt.buffer);
  v.setUint32(0, 0x20746d66, true); // 'fmt '
  v.setUint32(4, 16, true);
  v.setUint16(8, 1, true);
  v.setUint16(10, canais, true);
  v.setUint32(12, taxa, true);
  v.setUint32(16, (taxa * canais * bits) / 8, true);
  v.setUint16(20, (canais * bits) / 8, true);
  v.setUint16(22, bits, true);
  const corpo = [...'WAVE'].map((c) => c.charCodeAt(0));
  const dataHdr = new Uint8Array(8);
  new DataView(dataHdr.buffer).setUint32(0, 0x61746164, true);
  new DataView(dataHdr.buffer).setUint32(4, dataBytes.length, true);
  const partes = [Uint8Array.from(corpo), fmt, Uint8Array.from(listChunk), dataHdr, dataBytes];
  const tam = partes.reduce((s, p) => s + p.length, 0);
  const cab = new Uint8Array(8);
  cab.set([0x52, 0x49, 0x46, 0x46]);
  new DataView(cab.buffer).setUint32(4, tam, true);
  const out = new Uint8Array(8 + tam);
  out.set(cab, 0);
  let o = 8;
  for (const p of partes) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

test('juntarWav concatena dados, respeita chunk LIST e reescreve tamanhos', () => {
  const a = wav({ dados: Uint8Array.from([1, 2, 3, 4]), extra: true });
  const b = wav({ dados: Uint8Array.from([5, 6]) });
  const j = juntarWav([a, b]);
  const v = new DataView(j.buffer);
  assert.equal(String.fromCharCode(...j.subarray(0, 4)), 'RIFF');
  assert.equal(v.getUint32(4, true), j.length - 8);
  assert.equal(v.getUint32(40, true), 6);
  assert.deepEqual([...j.subarray(44)], [1, 2, 3, 4, 5, 6]);
});

test('juntarWav recusa formatos diferentes e entrada que não é WAV', () => {
  const a = wav({ dados: Uint8Array.from([1]) });
  const b = wav({ dados: Uint8Array.from([1]), taxa: 16000 });
  assert.throws(() => juntarWav([a, b]), /formatos/);
  assert.throws(() => juntarWav([Uint8Array.from([0, 1, 2])]), /WAV/);
  assert.throws(() => juntarWav([]), /nada/);
});
