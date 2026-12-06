import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../ui/SettingsGroup";
import { Input } from "../ui/Input";
import { Button } from "../ui/Button";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import type { EntradaDic } from "@/bindings";
import { useDitado } from "./useDitado";

const lista = (s: string) =>
  s
    .split(",")
    .map((x) => x.trim())
    .filter(Boolean);

const Linha: React.FC<{
  entrada: EntradaDic;
  onChange: (e: EntradaDic) => void;
  onRemove: () => void;
}> = ({ entrada, onChange, onRemove }) => {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-2 px-4 py-2">
      <Input
        className="min-w-32 flex-1"
        aria-label={t("lalia.ditado.dicionario.escrever")}
        defaultValue={entrada.escrever}
        onBlur={(e) =>
          e.target.value.trim() &&
          onChange({ ...entrada, escrever: e.target.value.trim() })
        }
      />
      <Input
        className="min-w-40 flex-1"
        aria-label={t("lalia.ditado.dicionario.ouvir")}
        placeholder={t("lalia.ditado.dicionario.ouvirExemplo")}
        defaultValue={(entrada.ouvir ?? []).join(", ")}
        onBlur={(e) => onChange({ ...entrada, ouvir: lista(e.target.value) })}
      />
      <Input
        className="min-w-32 flex-1"
        aria-label={t("lalia.ditado.dicionario.falar")}
        placeholder={t("lalia.ditado.dicionario.falarExemplo")}
        defaultValue={entrada.falar ?? ""}
        onBlur={(e) =>
          onChange({ ...entrada, falar: e.target.value.trim() || null })
        }
      />
      <Button variant="danger-ghost" size="sm" onClick={onRemove}>
        {t("lalia.ditado.remover")}
      </Button>
    </div>
  );
};

export const DicionarioSettings: React.FC = () => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  const [novo, setNovo] = useState("");
  if (!ditado) return null;

  const trocar = (i: number, e: EntradaDic) =>
    salvar({ dicionario: ditado.dicionario.map((x, j) => (j === i ? e : x)) });
  const adicionar = () => {
    const palavra = novo.trim();
    if (!palavra || ditado.dicionario.some((e) => e.escrever === palavra))
      return;
    salvar({
      dicionario: [
        ...ditado.dicionario,
        { escrever: palavra, ouvir: [], falar: null },
      ],
    });
    setNovo("");
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup
        title={t("lalia.ditado.dicionario.titulo")}
        description={t("lalia.ditado.dicionario.descricao")}
      >
        <ToggleSwitch
          checked={ditado.aprender_ia}
          onChange={(v) => salvar({ aprender_ia: v })}
          label={t("lalia.ditado.dicionario.aprender")}
          description={t("lalia.ditado.dicionario.aprenderDescricao")}
          grouped={true}
        />
        <div className="flex gap-2 px-4 py-3">
          <Input
            className="flex-1"
            placeholder={t("lalia.ditado.dicionario.novo")}
            value={novo}
            maxLength={80}
            onChange={(e) => setNovo(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing) adicionar();
            }}
          />
          <Button onClick={adicionar} disabled={!novo.trim()}>
            {t("lalia.ditado.adicionar")}
          </Button>
        </div>
        {ditado.dicionario.length > 0 && (
          <div className="grid grid-cols-3 gap-2 px-4 pt-2 text-xs text-ink-3 max-sm:hidden">
            <span>{t("lalia.ditado.dicionario.escrever")}</span>
            <span>{t("lalia.ditado.dicionario.ouvir")}</span>
            <span>{t("lalia.ditado.dicionario.falar")}</span>
          </div>
        )}
        {ditado.dicionario.map((e, i) => (
          <Linha
            key={`${i}-${e.escrever}`}
            entrada={e}
            onChange={(x) => trocar(i, x)}
            onRemove={() =>
              salvar({
                dicionario: ditado.dicionario.filter((_, j) => j !== i),
              })
            }
          />
        ))}
      </SettingsGroup>
    </div>
  );
};
