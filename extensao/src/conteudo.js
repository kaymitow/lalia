// Content script clássico (sem import). Injetado sob demanda pelo service worker.
// Lê o texto vivo da página, guarda o mapa texto->nó, destaca a frase e rola até ela.
// Não envia nada para a página nem para o service worker: só responde a comandos da extensão.
(() => {
  if (globalThis.__laliaConteudo) return;
  globalThis.__laliaConteudo = true;

  const IGNORADOS = new Set([
    'SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'SVG', 'NAV', 'ASIDE', 'HEADER', 'FOOTER',
    'SUP', 'BUTTON', 'FORM', 'INPUT', 'SELECT', 'TEXTAREA', 'FIGCAPTION', 'IFRAME', 'CANVAS',
    'VIDEO', 'AUDIO', 'OBJECT', 'EMBED', 'MATH',
  ]);
  const BLOCOS = new Set(['P', 'DIV', 'LI', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'BR', 'TR', 'SECTION', 'ARTICLE', 'BLOCKQUOTE', 'PRE', 'UL', 'OL']);
  // "Leia também", comentários, compartilhar, propaganda: pelo nome da classe ou do id.
  const RUIDO = /related|relacionad|leia-?_?tamb|comment|coment|share|compartilh|cookie|advert|publicidade|newsletter/i;

  // Estilo do destaque na página (CSS Custom Highlight). Criado uma vez, por textContent.
  const estilo = document.createElement('style');
  estilo.textContent = '::highlight(lalia-frase){background-color:rgba(184,80,47,.35);color:inherit}';
  (document.head || document.documentElement).appendChild(estilo);

  let segmentos = []; // { no, ini, fim }
  let bruto = '';

  function ruidoso(el) {
    if (el.getAttribute && (el.getAttribute('aria-hidden') === 'true' || el.hasAttribute('hidden'))) return true;
    const marca = `${el.className && typeof el.className === 'string' ? el.className : ''} ${el.id || ''}`;
    return RUIDO.test(marca);
  }

  // Seleção: lê o que a pessoa marcou, mesmo num menu ou num comentário; só pula código e estilo.
  const SEMPRE_IGNORADOS = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE']);

  function montar(raiz, filtrar) {
    segmentos = [];
    bruto = '';
    const andar = (no) => {
      if (no.nodeType === Node.TEXT_NODE) {
        const v = no.nodeValue || '';
        if (!v) return;
        segmentos.push({ no, ini: bruto.length, fim: bruto.length + v.length });
        bruto += v;
        return;
      }
      if (no.nodeType !== Node.ELEMENT_NODE) return;
      // tagName de SVG e MathML vem em minúsculas; localName em maiúsculas cobre os dois.
      const tag = no.localName.toUpperCase();
      if (SEMPRE_IGNORADOS.has(tag)) return;
      if (filtrar) {
        if (IGNORADOS.has(tag)) return;
        // A raiz nunca é ruído: um <body class="comments-open"> não pode apagar a página.
        if (no !== raiz && ruidoso(no)) return;
        // Menus fechados e texto escondido por CSS não são lidos.
        // display:contents não tem caixa e checkVisibility diz falso, mas os filhos aparecem.
        if (no.checkVisibility && !no.checkVisibility() && getComputedStyle(no).display !== 'contents') return;
      }
      if (BLOCOS.has(tag) && bruto && !bruto.endsWith('\n')) bruto += '\n';
      for (const filho of no.childNodes) andar(filho);
      if (BLOCOS.has(tag) && bruto && !bruto.endsWith('\n')) bruto += '\n';
    };
    andar(raiz);
  }

  // Intervalo do texto bruto coberto por um Range do DOM (inicio, fim).
  function intervaloDe(r) {
    let a = -1;
    let b = -1;
    for (const s of segmentos) {
      if (!r.intersectsNode(s.no)) continue;
      const ini = s.no === r.startContainer ? s.ini + r.startOffset : s.ini;
      const fim = s.no === r.endContainer ? s.ini + r.endOffset : s.fim;
      if (a < 0) a = ini;
      b = fim;
    }
    if (a < 0) return [0, 0];
    return [a, Math.max(a, b)];
  }

  function primeiroVisivel() {
    for (const s of segmentos) {
      const el = s.no.parentElement;
      if (!el) continue;
      const r = el.getBoundingClientRect();
      if (r.bottom > 0 && r.height > 0) return s.ini;
    }
    return 0;
  }

  function raizLeitura() {
    return document.querySelector('article') || document.querySelector('main') ||
      document.querySelector('[role=main]') || document.body;
  }

  function responder(msg) {
    if (msg.acao === 'texto') {
      const selecao = msg.modo === 'selecao';
      montar(selecao ? document.body : raizLeitura(), !selecao);
      const sel = window.getSelection();
      const temSelecao = sel && sel.rangeCount > 0 && !sel.isCollapsed && sel.toString().trim() !== '';
      if (msg.modo === 'selecao') {
        if (!temSelecao) return { erro: 'selecione um trecho antes' };
        const r = sel.getRangeAt(0);
        const [ini, fim] = intervaloDe(r);
        return { texto: bruto, inicio: ini, fim };
      }
      if (msg.modo === 'daqui') {
        if (temSelecao) {
          const r = sel.getRangeAt(0);
          return { texto: bruto, inicio: intervaloDe(r)[0], fim: bruto.length };
        }
        return { texto: bruto, inicio: primeiroVisivel(), fim: bruto.length };
      }
      return { texto: bruto, inicio: 0, fim: bruto.length };
    }
    if (msg.acao === 'destacar') {
      limpar();
      const a = dom(msg.inicio);
      const b = dom(msg.fim);
      if (!a || !b || !window.CSS || !CSS.highlights) return { ok: false };
      const r = document.createRange();
      r.setStart(a.no, a.off);
      r.setEnd(b.no, b.off);
      CSS.highlights.set('lalia-frase', new Highlight(r));
      const el = a.no.parentElement;
      if (el) {
        const reduz = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        el.scrollIntoView({ block: 'center', behavior: reduz ? 'auto' : 'smooth' });
      }
      return { ok: true };
    }
    if (msg.acao === 'limpar') {
      limpar();
      return { ok: true };
    }
    if (msg.acao === 'ultimaResposta') return ultimaResposta();
    return { erro: 'ação desconhecida' };
  }

  function limpar() {
    if (window.CSS && CSS.highlights) CSS.highlights.delete('lalia-frase');
  }

  // Converte posição do texto bruto para (nó, deslocamento).
  function dom(pos) {
    for (const s of segmentos) {
      if (pos >= s.ini && pos <= s.fim) return { no: s.no, off: pos - s.ini };
    }
    return null;
  }

  // Assistentes: seletores podem mudar. Sem teste contra os sites ao vivo.
  const SELETORES_IA = {
    'chatgpt.com': ['[data-message-author-role="assistant"]:last-of-type', '[data-message-author-role="assistant"]'],
    'claude.ai': ['[data-is-streaming="false"] .font-claude-message', '.font-claude-message'],
    'gemini.google.com': ['message-content', '.model-response-text'],
  };

  function ultimaResposta() {
    const host = location.hostname.replace(/^www\./, '');
    const chave = Object.keys(SELETORES_IA).find((h) => host === h || host.endsWith('.' + h));
    if (!chave) return { erro: 'site não suportado' };
    for (const sel of SELETORES_IA[chave]) {
      const todos = document.querySelectorAll(sel);
      const ultimo = todos[todos.length - 1];
      if (ultimo && ultimo.textContent.trim()) return { texto: ultimo.textContent.trim() };
    }
    return { erro: 'não achei a última resposta nesta página' };
  }

  chrome.runtime.onMessage.addListener((msg, sender, responderFn) => {
    // Só a extensão fala com este script: sem aba de origem e com o id desta extensão.
    if (sender.id !== chrome.runtime.id || sender.tab) return false;
    try {
      responderFn(responder(msg));
    } catch (e) {
      responderFn({ erro: 'falha ao ler a página' });
    }
    return false;
  });
})();
