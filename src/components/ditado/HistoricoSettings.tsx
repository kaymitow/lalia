import React from "react";
import { useTranslation } from "react-i18next";
import { ask } from "@tauri-apps/plugin-dialog";
import { commands } from "@/bindings";
import { SettingsGroup } from "../ui/SettingsGroup";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useDitado } from "./useDitado";
import { HistoryLimit } from "../settings/HistoryLimit";
import { RecordingRetentionPeriodSelector } from "../settings/RecordingRetentionPeriod";

/** Histórico opcional: guardar os ditados (e o áudio) ou não guardar nada. */
export const HistoricoSettings: React.FC = () => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  if (!ditado) return null;

  const mudarHistorico = async (ligar: boolean) => {
    if (!ligar) {
      // Ao desligar, pergunta o que fazer com o que já existe; "Não" mantém.
      const apagar = await ask(t("lalia.ditado.historico.perguntaApagar"), {
        title: t("lalia.ditado.historico.titulo"),
        kind: "warning",
        okLabel: t("lalia.ditado.historico.apagar"),
        cancelLabel: t("lalia.ditado.historico.manter"),
      });
      if (apagar) await commands.ditadoApagarHistorico();
    }
    await salvar({ guardar_historico: ligar });
  };

  return (
    <SettingsGroup
      title={t("lalia.ditado.historico.titulo")}
      description={t("lalia.ditado.historico.descricao")}
    >
      <ToggleSwitch
        checked={ditado.guardar_historico}
        onChange={mudarHistorico}
        label={t("lalia.ditado.historico.guardar")}
        description={t("lalia.ditado.historico.guardarDescricao")}
        grouped={true}
      />
      {ditado.guardar_historico && (
        <>
          <ToggleSwitch
            checked={ditado.guardar_audio}
            onChange={(v) => salvar({ guardar_audio: v })}
            label={t("lalia.ditado.historico.audio")}
            description={t("lalia.ditado.historico.audioDescricao")}
            grouped={true}
          />
          <HistoryLimit descriptionMode="tooltip" grouped={true} />
          <RecordingRetentionPeriodSelector
            descriptionMode="tooltip"
            grouped={true}
          />
        </>
      )}
    </SettingsGroup>
  );
};
