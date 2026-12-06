// Leitor de arquivos: PDF com texto (pdf.js) e EPUB (JSZip + higienização).
// Nada do arquivo sai desta página. O EPUB passa por higienizar(): sem scripts, sem recursos externos.
import * as pdfjs from '../vendor/pdf.min.mjs';
import { frasesComIntervalo } from './frases.js';
import { higienizar, textoDe } from './higienizar.js';

pdfjs.GlobalWorkerOptions.workerSrc = chrome.runtime.getURL('vendor/pdf.worker.min.mjs');

const $ = (id) => document.getElementById(id);
let frases = []; // { texto }

function mostrar(t) {
  $('estado').textContent = t;
}

async function lerPdf(bytes) {
  const doc = await pdfjs.getDocument({
    data: bytes,
    isEvalSupported: false,
    disableFontFace: true,
    useSystemFonts: false,
  }).promise;
  const partes = [];
  for (let p = 1; p <= doc.numPages; p++) {
    const pagina = await doc.getPage(p);
    const conteudo = await pagina.getTextContent();
    let linha = '';
    for (const item of conteudo.items) {
      if (!('str' in item)) continue;
      linha += item.str;
      if (item.hasEOL) {
        partes.push(linha);
        linha = '';
      }
    }
    if (linha) partes.push(linha);
  }
  return partes.join('\n').replace(/[ \t]+/g, ' ');
}

async function lerEpub(bytes) {
  const zip = await globalThis.JSZip.loadAsync(bytes);
  const container = await zip.file('META-INF/container.xml')?.async('string');
  const caminhoOpf = /full-path="([^"]+)"/.exec(container || '')?.[1];
  if (!caminhoOpf) throw new Error('EPUB sem container.xml');
  const opf = await zip.file(caminhoOpf)?.async('string');
  if (!opf) throw new Error('EPUB sem OPF');
  const base = caminhoOpf.includes('/') ? caminhoOpf.slice(0, caminhoOpf.lastIndexOf('/') + 1) : '';
  const parser = new DOMParser();
  const manifesto = new Map();
  for (const m of opf.matchAll(/<item\b[^>]*>/g)) {
    const id = /\bid="([^"]+)"/.exec(m[0])?.[1];
    const href = /\bhref="([^"]+)"/.exec(m[0])?.[1];
    if (id && href) manifesto.set(id, href);
  }
  const ordem = [...opf.matchAll(/<itemref\b[^>]*idref="([^"]+)"/g)].map((m) => manifesto.get(m[1])).filter(Boolean);
  const partes = [];
  for (const href of ordem.slice(0, 2000)) {
    let caminho;
    try {
      caminho = normalizarCaminho(base + decodeURIComponent(href));
    } catch {
      continue; // href com % inválido: pula o capítulo em vez de perder o livro
    }
    const xhtml = await zip.file(caminho)?.async('string');
    if (!xhtml) continue;
    // DOMParser não executa scripts nem carrega imagens ou folhas de estilo.
    const doc = parser.parseFromString(xhtml, 'text/html');
    partes.push(textoDe(higienizar(doc.body)));
  }
  return partes.join('\n\n');
}

function normalizarCaminho(c) {
  const saida = [];
  for (const seg of c.split('/')) {
    if (seg === '..') saida.pop();
    else if (seg && seg !== '.') saida.push(seg);
  }
  return saida.join('/');
}

function desenhar(texto) {
  const area = $('texto');
  area.textContent = '';
  frases = [];
  // Um parágrafo por quebra de linha; as frases saem parágrafo a parágrafo, na mesma ordem
  // que o service worker vai ler. Cada frase vira um span com índice, para destacar.
  for (const par of texto.split(/\n+/)) {
    const fs = frasesComIntervalo(par, 2000);
    if (fs.length === 0) continue;
    const p = document.createElement('p');
    for (const f of fs) {
      const span = document.createElement('span');
      span.className = 'frase';
      span.dataset.i = String(frases.length);
      span.textContent = f.texto + ' ';
      p.appendChild(span);
      frases.push({ texto: f.texto });
    }
    area.appendChild(p);
  }
  $('cartao-texto').hidden = false;
  mostrar(`${frases.length} frases. Pronto para ler.`);
}

async function abrir(arquivo) {
  if (!arquivo) return;
  if (arquivo.size > 60 * 1024 * 1024) return mostrar('Arquivo acima de 60 MB.');
  mostrar('Lendo o arquivo…');
  try {
    const bytes = new Uint8Array(await arquivo.arrayBuffer());
    const nome = arquivo.name.toLowerCase();
    const texto = nome.endsWith('.epub') ? await lerEpub(bytes) : await lerPdf(bytes);
    if (!texto.trim()) return mostrar('Não achei texto. Se for um PDF escaneado, ele não pode ser lido aqui.');
    desenhar(texto);
    $('ler').dataset.titulo = arquivo.name;
  } catch (e) {
    mostrar(`Não consegui abrir: ${e.message || e}`);
  }
}

function mensagem(msg) {
  if (msg?.acao === 'destacarDocumento') {
    document.querySelectorAll('.frase.atual').forEach((el) => el.classList.remove('atual'));
    const el = document.querySelector(`.frase[data-i="${Number(msg.i)}"]`);
    if (el) {
      el.classList.add('atual');
      el.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
    }
  }
}

function enviar(msg) {
  return chrome.runtime.sendMessage(msg).then((r) => {
    if (!r?.ok) throw new Error(r?.erro || 'falhou');
    return r;
  });
}

$('arquivo').addEventListener('change', (ev) => abrir(ev.target.files?.[0]));
$('ler').addEventListener('click', () => {
  enviar({ acao: 'lerDocumento', frases: frases.map((f) => f.texto), titulo: $('ler').dataset.titulo })
    .then(() => mostrar('Lendo.'))
    .catch((e) => mostrar(e.message));
});
$('parar').addEventListener('click', () => enviar({ acao: 'parar' }).catch(() => {}));
chrome.runtime.onMessage.addListener((msg, sender) => {
  if (sender.id !== chrome.runtime.id || !sender.url || new URL(sender.url).origin !== location.origin) return false;
  mensagem(msg);
  return false;
});
