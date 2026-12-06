import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ehIngles, detectarIngles, prepararTradutor, criarCache, traduzirFrase, INDISPONIVEL } from '../src/traducao.js';
import { frasesComIntervalo } from '../src/frases.js';
import { TEXTOS, t } from '../src/textos.js';

const INGLES = 'The house was built in 1890. It has three floors and the roof is made of slate. Many people visit it today.';
const PORTUGUES = 'A casa foi construída em 1890. Ela tem três andares e o telhado é de ardósia. Muitas pessoas a visitam hoje.';

// ---------- detecção de idioma ----------
test('ehIngles reconhece frase em inglês', () => {
  assert.equal(ehIngles(INGLES), true);
});

test('ehIngles não confunde português com inglês', () => {
  assert.equal(ehIngles(PORTUGUES), false);
  assert.equal(ehIngles('Oi, tudo bem? Vamos ao cinema hoje à noite.'), false);
});

test('ehIngles não se confunde com inglês cheio de "a" e "do"', () => {
  assert.equal(ehIngles('A man is a doer. Do what a good man can do, and do it as a friend would.'), true);
});

test('ehIngles exige palavras suficientes e não vê inglês em mistura equilibrada', () => {
  assert.equal(ehIngles('Hello'), false);
  assert.equal(ehIngles(''), false);
  assert.equal(ehIngles(undefined), false);
  assert.equal(ehIngles('O the de and a para of que in o'), false);
});

test('detectarIngles usa o detector do Chrome quando o modelo está pronto', async () => {
  const api = {
    LanguageDetector: {
      availability: async () => 'available',
      create: async () => ({ detect: async () => [{ detectedLanguage: 'en', confidence: 0.9 }] }),
    },
  };
  assert.equal(await detectarIngles('Oi, tudo bem?', api), true);
  api.LanguageDetector.create = async () => ({ detect: async () => [{ detectedLanguage: 'pt', confidence: 0.95 }] });
  assert.equal(await detectarIngles(INGLES, api), false);
});

test('detectarIngles cai na heurística sem detector, com modelo a baixar ou com erro', async () => {
  assert.equal(await detectarIngles(INGLES, {}), true);
  assert.equal(await detectarIngles(PORTUGUES, {}), false);
  const baixando = { LanguageDetector: { availability: async () => 'downloadable' } };
  assert.equal(await detectarIngles(INGLES, baixando), true);
  const quebrado = {
    LanguageDetector: { availability: async () => 'available', create: async () => { throw new Error('x'); } },
  };
  assert.equal(await detectarIngles(INGLES, quebrado), true);
});

// ---------- Translator API (mock) ----------
test('prepararTradutor recusa quando a API não existe ou não tem o par', async () => {
  await assert.rejects(prepararTradutor({}), (e) => e.message === INDISPONIVEL);
  await assert.rejects(
    prepararTradutor({ Translator: { availability: async () => 'unavailable' } }),
    (e) => e.message === INDISPONIVEL,
  );
});

test('prepararTradutor cria en->pt e mostra o progresso do download', async () => {
  const visto = [];
  let par;
  const api = {
    Translator: {
      availability: async (p) => {
        par = p;
        return 'downloadable';
      },
      create: async (opcoes) => {
        const ouvintes = {};
        opcoes.monitor({ addEventListener: (nome, f) => (ouvintes[nome] = f) });
        ouvintes.downloadprogress({ loaded: 0.5 });
        return { translate: async (s) => `pt:${s}` };
      },
    },
  };
  const tr = await prepararTradutor(api, (n) => visto.push(n));
  assert.deepEqual(par, { sourceLanguage: 'en', targetLanguage: 'pt' });
  assert.deepEqual(visto, [50]);
  assert.equal(await tr.traduzir('Hi'), 'pt:Hi');
});

// ---------- cache e mapeamento de frases ----------
test('traduzirFrase devolve a tradução de cada frase original, na mesma ordem', async () => {
  const frases = frasesComIntervalo(INGLES).map((f) => f.texto);
  const cache = criarCache();
  const traduzidas = [];
  for (const f of frases) traduzidas.push(await traduzirFrase('pag', f, cache, async (s) => `PT<${s}>`));
  assert.equal(traduzidas.length, frases.length);
  traduzidas.forEach((p, i) => assert.equal(p, `PT<${frases[i]}>`));
});

test('mesma página e mesma posição, texto diferente: não reaproveita a tradução errada', async () => {
  // Seleção a partir do meio da página: a frase 0 da seleção não é a frase 0 da página.
  const cache = criarCache();
  const tr = async (s) => `pt:${s}`;
  assert.equal(await traduzirFrase('pag', 'First sentence of the page.', cache, tr), 'pt:First sentence of the page.');
  assert.equal(await traduzirFrase('pag', 'Selected paragraph.', cache, tr), 'pt:Selected paragraph.');
});

test('frase vazia vira vazia sem chamar o tradutor', async () => {
  let chamadas = 0;
  const r = await traduzirFrase('pag', '   ', criarCache(), async () => {
    chamadas++;
    return 'x';
  });
  assert.equal(r, '');
  assert.equal(chamadas, 0);
});

test('cache por página e índice: não repete a tradução e não mistura páginas', async () => {
  const cache = criarCache();
  let chamadas = 0;
  const tr = async (s) => {
    chamadas++;
    return `pt:${s}`;
  };
  await traduzirFrase('a', 'Hello', cache, tr);
  await traduzirFrase('a', 'Hello', cache, tr);
  assert.equal(chamadas, 1);
  assert.equal(await traduzirFrase('b', 'Hello', cache, tr), 'pt:Hello');
  assert.equal(chamadas, 2);
  assert.equal(cache.tamanho, 2);
});

test('pedidos simultâneos da mesma frase traduzem uma vez só', async () => {
  const cache = criarCache();
  let chamadas = 0;
  const tr = async (s) => {
    chamadas++;
    await new Promise((ok) => setTimeout(ok, 5));
    return `pt:${s}`;
  };
  const [x, y] = await Promise.all([traduzirFrase('a', 'Hi', cache, tr), traduzirFrase('a', 'Hi', cache, tr)]);
  assert.equal(x, 'pt:Hi');
  assert.equal(y, 'pt:Hi');
  assert.equal(chamadas, 1);
});

test('erro na tradução não fica no cache: a próxima tentativa refaz', async () => {
  const cache = criarCache();
  await assert.rejects(traduzirFrase('a', 'Hi', cache, async () => { throw new Error('falhou'); }));
  assert.equal(cache.tamanho, 0);
  assert.equal(await traduzirFrase('a', 'Hi', cache, async () => 'oi'), 'oi');
});

// ---------- textos ----------
test('pt e en têm as mesmas chaves de tradução', () => {
  assert.deepEqual(Object.keys(TEXTOS.en).sort(), Object.keys(TEXTOS.pt).sort());
});

test('t troca o idioma, cai em pt e preenche {n}', () => {
  assert.equal(t('traducao.ler', {}, 'en'), 'Read in Portuguese');
  assert.equal(t('traducao.ler', {}, 'pt'), 'Ler em português');
  assert.equal(t('traducao.baixando', { n: 42 }, 'pt'), 'Baixando a tradução: 42%');
  assert.equal(t('chave.inexistente', {}, 'en'), 'chave.inexistente');
});
