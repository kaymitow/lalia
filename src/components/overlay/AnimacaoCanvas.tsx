// canvas da animação da pílula. Lê os níveis de um ref (sem setState),
// suaviza com mola e desenha a 60 fps enquanto estiver ativo ou ainda subindo/descendo.
import React, { useEffect, useRef } from "react";
import { type AnimacaoId, desenhar, NIVEIS, suavizar } from "./animacoes";

type Props = {
  animacao: AnimacaoId;
  /** Níveis do microfone (16 faixas, 0 a 1). Escritos fora do React. */
  niveis: React.MutableRefObject<number[]>;
  /** Com `false` a animação recolhe para o repouso e o loop para quando chegar lá. */
  ativo: boolean;
  /** Cor do traço, em CSS; "currentColor" usa a cor (`color`) do próprio canvas. */
  cor: string;
  largura: number;
  altura: number;
  className?: string;
};

/** Tempo para a amplitude subir ou descer ao entrar e sair (segundos). */
const TAU_AMPLITUDE = 0.12;
const QUADRO_MS = 1000 / 60;

const reduzirMovimento = () =>
  typeof window !== "undefined" &&
  !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

export const AnimacaoCanvas: React.FC<Props> = ({
  animacao,
  niveis,
  ativo,
  cor,
  largura,
  altura,
  className,
}) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  // Tudo que o loop usa fica em refs: o loop nunca re-renderiza o React.
  const props = useRef({ animacao, ativo, cor, largura, altura });
  props.current = { animacao, ativo, cor, largura, altura };
  const suavRef = useRef<number[]>(Array(NIVEIS).fill(0));
  const amplitudeRef = useRef(0);
  const tempoRef = useRef(0);
  const frameRef = useRef(0);
  const rodandoRef = useRef(false);
  const ultimoRef = useRef(0);

  // Desenha um quadro. Devolve a amplitude atual (0 a 1).
  const quadroDe = (dt: number): number => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    const p = props.current;
    if (!canvas || !ctx) return 0;
    const dpr = window.devicePixelRatio || 1;
    const alvoAmp = p.ativo ? 1 : 0;
    amplitudeRef.current +=
      (alvoAmp - amplitudeRef.current) * (1 - Math.exp(-dt / TAU_AMPLITUDE));
    const amp = amplitudeRef.current;

    // Quem não está ativo leva as faixas a zero. Quando ativo, segue o microfone.
    const alvo = p.ativo ? niveis.current : Array(NIVEIS).fill(0);
    suavizar(suavRef.current, alvo, dt);
    const v = suavRef.current.map((x) => x * amp);
    const media = v.reduce((s, x) => s + x, 0) / NIVEIS;

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    desenhar(p.animacao, {
      ctx,
      w: p.largura,
      h: p.altura,
      v,
      media,
      t: tempoRef.current,
      // "currentColor": a cor CSS do canvas, que segue o tema e a cor de destaque.
      cor: p.cor === "currentColor" ? getComputedStyle(canvas).color : p.cor,
    });
    return amp;
  };

  // Loop de 60 fps. Para sozinho quando inativo e já recolhido (CPU parada ~0%).
  const loop = (agora: number) => {
    if (agora - ultimoRef.current < QUADRO_MS - 1) {
      frameRef.current = requestAnimationFrame(loop);
      return;
    }
    const dt = Math.min(0.1, (agora - ultimoRef.current) / 1000);
    ultimoRef.current = agora;
    tempoRef.current += dt;
    const amp = quadroDe(dt);
    const parado =
      !props.current.ativo &&
      amp < 0.002 &&
      suavRef.current.every((x) => x < 0.002);
    if (parado) {
      rodandoRef.current = false;
      return;
    }
    frameRef.current = requestAnimationFrame(loop);
  };

  // Tamanho do canvas acompanha o DPR da tela (nítido em monitor de 150%).
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(largura * dpr);
    canvas.height = Math.round(altura * dpr);
    quadroDe(0);
  }, [largura, altura]);

  // Liga o loop quando fica ativo (ou troca de animação com ele ligado).
  useEffect(() => {
    if (reduzirMovimento()) {
      // Sem movimento: a faixa fica fixa e só responde ao nível a cada 250 ms.
      const id = setInterval(() => {
        const alvo = props.current.ativo
          ? niveis.current
          : Array(NIVEIS).fill(0);
        suavRef.current = alvo.map((x) => Math.max(0.25, x));
        amplitudeRef.current = props.current.ativo ? 1 : 0.5;
        quadroDe(0.25);
      }, 250);
      return () => clearInterval(id);
    }
    if (ativo && !rodandoRef.current) {
      rodandoRef.current = true;
      ultimoRef.current = performance.now();
      frameRef.current = requestAnimationFrame(loop);
    }
    // Quando `ativo` cai, o loop atual termina sozinho ao recolher.
  }, [ativo, animacao]);

  useEffect(() => {
    return () => {
      cancelAnimationFrame(frameRef.current);
      rodandoRef.current = false;
    };
  }, []);

  return (
    <canvas
      ref={canvasRef}
      className={className}
      style={{ width: largura, height: altura, display: "block" }}
      aria-hidden="true"
    />
  );
};

export default AnimacaoCanvas;
