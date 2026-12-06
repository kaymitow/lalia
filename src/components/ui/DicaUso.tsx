// dica de primeiro uso. Abre sozinha na primeira vez; "Como usar" reabre quando quiser.
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { CircleHelp } from "lucide-react";
import { Button } from "./Button";
import { useDitado } from "../ditado/useDitado";

interface DicaUsoProps {
  /** Chave em `lalia.dicas.<id>` (titulo e passos) e o id guardado em `ditado.dicas_vistas`. */
  id: string;
  /** Quantos passos a dica tem (3 a 5). */
  passos: number;
}

export const DicaUso: React.FC<DicaUsoProps> = ({ id, passos }) => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  const [reaberta, setReaberta] = useState(false);
  if (!ditado) return null;

  const vista = ditado.dicas_vistas.includes(id);
  const aberta = !vista || reaberta;

  const fechar = (guardar: boolean) => {
    setReaberta(false);
    if (guardar && !vista)
      void salvar({ dicas_vistas: [...ditado.dicas_vistas, id] });
  };

  if (!aberta) {
    return (
      <div className="flex justify-end">
        <button
          type="button"
          onClick={() => setReaberta(true)}
          className="inline-flex cursor-pointer items-center gap-1 rounded-md px-2 py-1 text-xs text-ink-3 transition-colors hover:text-text"
        >
          <CircleHelp size={14} aria-hidden="true" />
          {t("lalia.dicas.comoUsar")}
        </button>
      </div>
    );
  }

  return (
    <section
      aria-label={t(`lalia.dicas.${id}.titulo`)}
      className="rounded-lg border border-logo-primary/40 bg-logo-primary/10 px-5 py-4"
    >
      <h3 className="flex items-center gap-2 text-sm font-semibold text-text">
        <CircleHelp size={16} aria-hidden="true" />
        {t(`lalia.dicas.${id}.titulo`)}
      </h3>
      <ol className="mt-2 list-decimal space-y-1 pl-5 text-sm text-ink-2">
        {Array.from({ length: passos }, (_, i) => (
          <li key={i}>{t(`lalia.dicas.${id}.p${i + 1}`)}</li>
        ))}
      </ol>
      <div className="mt-3 flex flex-wrap gap-2">
        <Button size="sm" onClick={() => fechar(true)}>
          {t("lalia.dicas.entendi")}
        </Button>
        <Button size="sm" variant="secondary" onClick={() => fechar(true)}>
          {t("lalia.dicas.naoMostrar")}
        </Button>
      </div>
    </section>
  );
};
