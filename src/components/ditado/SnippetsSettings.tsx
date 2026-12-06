import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../ui/SettingsGroup";
import { Input } from "../ui/Input";
import { Textarea } from "../ui/Textarea";
import { Button } from "../ui/Button";
import { useDitado } from "./useDitado";

export const SnippetsSettings: React.FC = () => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  const [gatilho, setGatilho] = useState("");
  const [texto, setTexto] = useState("");
  if (!ditado) return null;

  const adicionar = () => {
    const g = gatilho.trim();
    if (!g || !texto.trim() || ditado.snippets.some((s) => s.gatilho === g))
      return;
    salvar({ snippets: [...ditado.snippets, { gatilho: g, texto }] });
    setGatilho("");
    setTexto("");
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup
        title={t("lalia.ditado.snippets.titulo")}
        description={t("lalia.ditado.snippets.descricao")}
      >
        <div className="flex flex-col gap-2 px-4 py-3">
          <Input
            placeholder={t("lalia.ditado.snippets.gatilho")}
            value={gatilho}
            maxLength={80}
            onChange={(e) => setGatilho(e.target.value)}
          />
          <Textarea
            variant="compact"
            placeholder={t("lalia.ditado.snippets.texto")}
            value={texto}
            onChange={(e) => setTexto(e.target.value)}
          />
          <div>
            <Button
              onClick={adicionar}
              disabled={!gatilho.trim() || !texto.trim()}
            >
              {t("lalia.ditado.adicionar")}
            </Button>
          </div>
        </div>
        {ditado.snippets.map((s, i) => (
          <div
            key={`${i}-${s.gatilho}`}
            className="flex items-start gap-3 px-4 py-2"
          >
            <div className="min-w-0 flex-1">
              <div className="text-sm font-semibold">{s.gatilho}</div>
              <div className="whitespace-pre-wrap break-words text-sm text-ink-2">
                {s.texto}
              </div>
            </div>
            <Button
              variant="danger-ghost"
              size="sm"
              onClick={() =>
                salvar({ snippets: ditado.snippets.filter((_, j) => j !== i) })
              }
            >
              {t("lalia.ditado.remover")}
            </Button>
          </div>
        ))}
      </SettingsGroup>
    </div>
  );
};
