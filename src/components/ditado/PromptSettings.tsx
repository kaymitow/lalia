import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import type { Receita } from "@/bindings";
import { SettingsGroup } from "../ui/SettingsGroup";
import { SettingContainer } from "../ui/SettingContainer";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { Select } from "../ui/Select";
import { Button } from "../ui/Button";
import { ShortcutInput } from "../settings/ShortcutInput";
import { useDitado } from "./useDitado";
import { DicaUso } from "@/components/ui/DicaUso";

export const PromptSettings: React.FC = () => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  const [receitas, setReceitas] = useState<Receita[]>([]);
  const [pasta, setPasta] = useState("");

  useEffect(() => {
    commands.ditadoReceitas().then((r) => {
      if (r.status === "ok") setReceitas(r.data);
    });
    commands.ditadoReceitasPasta().then((r) => {
      if (r.status === "ok") setPasta(r.data);
    });
  }, []);

  if (!ditado) return null;

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <DicaUso id="prompt" passos={3} />
      <SettingsGroup
        title={t("lalia.ditado.prompt.titulo")}
        description={t("lalia.ditado.prompt.descricao")}
      >
        <ShortcutInput shortcutId="lalia_prompt" grouped={true} />
        <SettingContainer
          title={t("lalia.ditado.prompt.receita")}
          description={t("lalia.ditado.prompt.receitaDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-56"
            value={ditado.receita}
            options={receitas.map((r) => ({ value: r.id, label: r.titulo }))}
            onChange={(v) => v && salvar({ receita: v })}
          />
        </SettingContainer>
        <ToggleSwitch
          checked={ditado.prompt_previa}
          onChange={(v) => salvar({ prompt_previa: v })}
          label={t("lalia.ditado.prompt.previa")}
          description={t("lalia.ditado.prompt.previaDescricao")}
          grouped={true}
        />
        <SettingContainer
          title={t("lalia.ditado.prompt.pasta")}
          description={t("lalia.ditado.prompt.pastaDescricao")}
          grouped={true}
          layout="stacked"
        >
          <div className="flex items-center gap-2">
            <code className="min-w-0 flex-1 truncate text-xs text-ink-2">
              {pasta}
            </code>
            <Button
              variant="secondary"
              size="sm"
              disabled={!pasta}
              onClick={() => commands.ditadoAbrirPasta(pasta)}
            >
              {t("lalia.ditado.abrirPasta")}
            </Button>
          </div>
        </SettingContainer>
      </SettingsGroup>
    </div>
  );
};
