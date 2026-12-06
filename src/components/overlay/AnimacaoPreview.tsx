// prévia das animações da pílula, para a tela Aparência. Usa níveis simulados.
import React, { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { ANIMACOES, type AnimacaoId, NIVEIS } from "./animacoes";
import { AnimacaoCanvas } from "./AnimacaoCanvas";

type Props = {
  animacao: AnimacaoId;
  onChange?: (id: AnimacaoId) => void;
  /** Cor do traço; padrão: a cor de destaque do tema. */
  cor?: string;
};

/** Níveis de fala simulados: ondas somadas em fases diferentes, para a prévia ficar viva. */
function nivelSimulado(faixa: number, t: number): number {
  const base = 0.5 + 0.5 * Math.sin(t * 2.1 + faixa * 0.7);
  const rajada = 0.5 + 0.5 * Math.sin(t * 5.3 + faixa * 1.9);
  return Math.max(0, Math.min(1, 0.15 + 0.55 * base * rajada));
}

export const AnimacaoPreview: React.FC<Props> = ({
  animacao,
  onChange,
  cor = "currentColor",
}) => {
  const { t } = useTranslation();
  const niveis = useRef<number[]>(Array(NIVEIS).fill(0));

  // Atualiza os níveis simulados sem re-renderizar: o canvas lê o ref.
  useEffect(() => {
    const inicio = performance.now();
    const id = setInterval(() => {
      const seg = (performance.now() - inicio) / 1000;
      niveis.current = niveis.current.map((_, i) => nivelSimulado(i, seg));
    }, 40);
    return () => clearInterval(id);
  }, []);

  return (
    <div className="flex flex-col gap-3">
      <div className="flex h-14 items-center justify-center rounded-lg bg-black/5 text-logo-primary dark:bg-white/5">
        <AnimacaoCanvas
          animacao={animacao}
          niveis={niveis}
          ativo
          cor={cor}
          largura={96}
          altura={36}
        />
      </div>
      {onChange && (
        <div className="flex flex-wrap gap-2">
          {ANIMACOES.map((id) => (
            <button
              key={id}
              type="button"
              aria-pressed={id === animacao}
              onClick={() => onChange(id)}
              className={`rounded-md border px-2 py-1 text-xs ${
                id === animacao
                  ? "border-current font-semibold"
                  : "border-transparent opacity-70 hover:opacity-100"
              }`}
            >
              {t(`lalia.ditado.animacao.${id}`)}
            </button>
          ))}
        </div>
      )}
    </div>
  );
};

export default AnimacaoPreview;
