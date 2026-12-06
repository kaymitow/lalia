// animações da pílula. Desenho em canvas, fora do React: o overlay guarda os
// níveis do microfone num ref e a cada quadro (requestAnimationFrame) estas funções desenham.
export const ANIMACOES = [
  "barras",
  "circulo",
  "onda",
  "pontinhos",
  "orbe",
  "concentricas",
  "espelhado",
  "logo",
] as const;

export type AnimacaoId = (typeof ANIMACOES)[number];

export const ANIMACAO_PADRAO: AnimacaoId = "barras";

export const eAnimacao = (valor: string): valor is AnimacaoId =>
  (ANIMACOES as readonly string[]).includes(valor);

/** Níveis do microfone: 16 faixas de FFT, de 0 a 1. */
export const NIVEIS = 16;

/** Tempos de subida e descida (segundos): sobe rápido na voz, cai devagar. */
const TAU_SUBIDA = 0.035;
const TAU_DESCIDA = 0.16;

/** Mola de primeira ordem: cada faixa sobe e desce com tempos diferentes, sem saltos. */
export function suavizar(atual: number[], alvo: number[], dt: number): void {
  for (let i = 0; i < atual.length; i++) {
    const tau = (alvo[i] ?? 0) > atual[i] ? TAU_SUBIDA : TAU_DESCIDA;
    const k = 1 - Math.exp(-dt / tau);
    atual[i] += ((alvo[i] ?? 0) - atual[i]) * k;
  }
}

export type Quadro = {
  ctx: CanvasRenderingContext2D;
  /** Tamanho em pixels CSS (o contexto já vem com a escala do DPR). */
  w: number;
  h: number;
  /** Níveis já suavizados e multiplicados pela amplitude (0 a 1). */
  v: number[];
  /** Nível médio já suavizado (0 a 1). */
  media: number;
  /** Tempo em segundos, para o movimento contínuo. */
  t: number;
  cor: string;
};

/** Ganho visual: sobe pouco voz baixa e não passa do teto. */
const ganho = (x: number) => Math.pow(Math.min(1, Math.max(0, x)), 0.6);

/** Média das faixas do grupo `i` de `n` grupos. */
function banda(v: number[], i: number, n: number): number {
  const a = Math.floor((i * NIVEIS) / n);
  const b = Math.max(a + 1, Math.floor(((i + 1) * NIVEIS) / n));
  let soma = 0;
  for (let k = a; k < b; k++) soma += v[k] ?? 0;
  return soma / (b - a);
}

function barraArredondada(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
): void {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, Math.min(w, h) / 2);
  ctx.fill();
}

// Cada desenho recebe o quadro e não guarda estado: tudo sai de `v`, `media` e `t`.
const desenhos: Record<AnimacaoId, (q: Quadro) => void> = {
  barras({ ctx, w, h, v, cor }) {
    const n = 9;
    const gap = 3;
    const bw = (w - gap * (n - 1)) / n;
    const minH = 3;
    ctx.fillStyle = cor;
    for (let i = 0; i < n; i++) {
      const bh = minH + ganho(banda(v, i, n)) * (h - minH);
      barraArredondada(ctx, i * (bw + gap), (h - bh) / 2, bw, bh);
    }
  },

  circulo({ ctx, w, h, media, t, cor }) {
    const r0 = Math.min(w, h) * 0.16;
    const r = r0 + ganho(media) * Math.min(w, h) * 0.3;
    const pulso = 1 + 0.04 * Math.sin(t * 2.4);
    ctx.fillStyle = cor;
    ctx.globalAlpha = 0.9;
    ctx.beginPath();
    ctx.arc(w / 2, h / 2, r * pulso, 0, Math.PI * 2);
    ctx.fill();
    ctx.globalAlpha = 1;
  },

  onda({ ctx, w, h, v, t, cor }) {
    const pontos = 32;
    const amp = h * 0.42;
    ctx.strokeStyle = cor;
    ctx.lineWidth = 2.2;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    for (let p = 0; p <= pontos; p++) {
      const x = (p / pontos) * w;
      const grupo = Math.min(8, Math.floor((p / pontos) * 9));
      const f = ganho(banda(v, grupo, 9));
      const y = h / 2 + Math.sin(p * 0.9 - t * 6) * amp * (0.15 + f * 0.85);
      if (p === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  },

  pontinhos({ ctx, w, h, v, cor }) {
    const n = 7;
    const passo = w / n;
    const maxR = Math.min(h / 2, 6);
    ctx.fillStyle = cor;
    for (let i = 0; i < n; i++) {
      const r = 1.4 + ganho(banda(v, i, n)) * (maxR - 1.4);
      ctx.beginPath();
      ctx.arc(passo * i + passo / 2, h / 2, r, 0, Math.PI * 2);
      ctx.fill();
    }
  },

  orbe({ ctx, w, h, media, cor }) {
    const cx = w / 2;
    const cy = h / 2;
    const r = Math.min(w, h) * (0.22 + ganho(media) * 0.26);
    const brilho = ctx.createRadialGradient(cx, cy, 0, cx, cy, r * 1.6);
    brilho.addColorStop(0, cor);
    brilho.addColorStop(0.55, cor);
    brilho.addColorStop(1, "rgba(0,0,0,0)");
    ctx.globalAlpha = 0.35 + ganho(media) * 0.5;
    ctx.fillStyle = brilho;
    ctx.beginPath();
    ctx.arc(cx, cy, r * 1.6, 0, Math.PI * 2);
    ctx.fill();
    ctx.globalAlpha = 1;
  },

  concentricas({ ctx, w, h, media, t, cor }) {
    const cx = w / 2;
    const cy = h / 2;
    const maxR = Math.min(w, h) / 2;
    ctx.strokeStyle = cor;
    ctx.lineWidth = 1.6;
    for (let k = 0; k < 3; k++) {
      const p = (t * 0.7 + k / 3) % 1;
      const r = maxR * (0.2 + p * (0.55 + ganho(media) * 0.45));
      ctx.globalAlpha = (1 - p) * 0.9;
      ctx.beginPath();
      ctx.arc(cx, cy, r, 0, Math.PI * 2);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  },

  espelhado({ ctx, w, h, v, cor }) {
    const n = 12;
    const gap = 2;
    const bw = (w - gap * (n - 1)) / n;
    const meio = h / 2;
    ctx.fillStyle = cor;
    for (let i = 0; i < n; i++) {
      const bh = 1.5 + ganho(banda(v, i, n)) * (meio - 1.5);
      barraArredondada(ctx, i * (bw + gap), meio - bh, bw, bh * 2);
    }
  },

  logo({ ctx, w, h, v, t, cor }) {
    // Mesmas geometrias do logo da Lalia (viewBox 120 x 90), centradas na caixa.
    const x0 = 14.5;
    const x1 = 109;
    const y0 = 18.5;
    const y1 = 75.5;
    const s = Math.min(w / (x1 - x0), h / (y1 - y0));
    ctx.save();
    ctx.translate(
      (w - (x1 - x0) * s) / 2 - x0 * s,
      (h - (y1 - y0) * s) / 2 - y0 * s,
    );
    ctx.scale(s, s);
    // Barras de som: x, altura base, opacidade. Centro vertical em y = 51.
    const barras: [number, number, number][] = [
      [70, 22, 1],
      [81, 42, 0.75],
      [92, 26, 0.55],
      [103, 14, 0.35],
    ];
    barras.forEach(([x, base, opacidade], i) => {
      const f = 0.45 + 0.55 * ganho(banda(v, i * 4, 16));
      const bh = base * (f * (1 + 0.04 * Math.sin(t * 3 + i)));
      ctx.globalAlpha = opacidade;
      ctx.fillStyle = cor;
      ctx.beginPath();
      ctx.roundRect(x, 51 - bh / 2, 6, bh, 3);
      ctx.fill();
    });
    ctx.globalAlpha = 1;
    // O λ, com o traço grosso e arredondado do logo.
    ctx.strokeStyle = cor;
    ctx.lineWidth = 7;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.stroke(new Path2D("M18 72 L38 22 L60 72 M38 22 L28 22"));
    ctx.restore();
  },
};

/** Desenha um quadro da animação `id`. */
export function desenhar(id: AnimacaoId, quadro: Quadro): void {
  const { ctx, w, h } = quadro;
  ctx.clearRect(0, 0, w, h);
  desenhos[id](quadro);
}
