import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { commands } from "@/bindings";
import { Textarea } from "../ui/Textarea";
import { Button } from "../ui/Button";

/** Prévia do prompt: aparece quando o modo Prompt termina; só cola quando o usuário confirma. */
export const PreviaPrompt: React.FC = () => {
  const { t } = useTranslation();
  const [texto, setTexto] = useState<string | null>(null);

  useEffect(() => {
    const un = listen<{ texto: string }>("lalia-previa", (e) =>
      setTexto(e.payload.texto),
    );
    return () => {
      un.then((f) => f());
    };
  }, []);

  if (texto === null) return null;

  const colar = async () => {
    const txt = texto;
    setTexto(null);
    await commands.ditadoColarPrevia(txt);
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={t("lalia.ditado.previa.titulo")}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
    >
      <div className="flex w-full max-w-2xl flex-col gap-3 rounded-lg border border-line bg-surface p-4 shadow-lg">
        <h2 className="font-display text-lg font-semibold">
          {t("lalia.ditado.previa.titulo")}
        </h2>
        <Textarea
          className="min-h-56"
          value={texto}
          onChange={(e) => setTexto(e.target.value)}
          autoFocus
        />
        <div className="flex justify-end gap-2">
          <Button variant="secondary" onClick={() => setTexto(null)}>
            {t("lalia.ditado.previa.descartar")}
          </Button>
          <Button onClick={colar}>{t("lalia.ditado.previa.colar")}</Button>
        </div>
      </div>
    </div>
  );
};
