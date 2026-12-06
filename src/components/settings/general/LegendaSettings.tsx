// a legenda ao vivo, na tela Geral: ligar, o idioma do áudio e a tradução.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { commands, type LegendaConfig } from "@/bindings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { Select } from "../../ui/Select";

// Os nomes dos idiomas são os do "Traduzir todo ditado para".
const IDIOMAS = ["auto", "pt", "en", "es", "fr", "it", "de"];
const TRADUZIR = ["nao", "en", "es", "fr", "it", "de", "pt"];

export const LegendaSettings: React.FC = () => {
  const { t } = useTranslation();
  const [ligada, setLigada] = useState(false);
  const [config, setConfig] = useState<LegendaConfig | null>(null);
  const [semIa, setSemIa] = useState(false);

  useEffect(() => {
    commands.legendaLigada().then(setLigada);
    commands.legendaObterConfig().then(setConfig);
    commands.ditadoIaEstado().then((e) => setSemIa(e === "desligada"));
    // A bandeja e uma falha também ligam e desligam.
    const parar = listen<boolean>("legenda-estado", (e) =>
      setLigada(e.payload),
    );
    return () => {
      parar.then((f) => f());
    };
  }, []);

  if (!config) return null;

  const salvar = (mudanca: Partial<LegendaConfig>) => {
    const nova = { ...config, ...mudanca };
    setConfig(nova);
    commands.legendaSalvarConfig(nova);
  };

  return (
    <SettingsGroup
      title={t("lalia.legenda.titulo")}
      description={t("lalia.legenda.descricao")}
    >
      <ToggleSwitch
        checked={ligada}
        onChange={(v) => commands.legendaLigar(v)}
        label={t("lalia.legenda.ligar")}
        description={t("lalia.legenda.ligarDescricao")}
        grouped={true}
      />
      <SettingContainer
        title={t("lalia.legenda.idioma")}
        description={t("lalia.legenda.idiomaDescricao")}
        grouped={true}
      >
        <Select
          className="min-w-48"
          value={config.idioma}
          options={IDIOMAS.map((c) => ({
            value: c,
            label:
              c === "auto"
                ? t("lalia.legenda.idiomaAuto")
                : t(`lalia.ditado.limpeza.traduzir_${c}`),
          }))}
          onChange={(v) => v && salvar({ idioma: v })}
        />
      </SettingContainer>
      <SettingContainer
        title={t("lalia.legenda.traduzir")}
        description={t(
          semIa
            ? "lalia.legenda.traduzirSemIa"
            : "lalia.legenda.traduzirDescricao",
        )}
        descriptionMode="inline"
        grouped={true}
      >
        <Select
          className="min-w-48"
          value={config.traduzir_para || "nao"}
          options={TRADUZIR.map((c) => ({
            value: c,
            label: t(`lalia.ditado.limpeza.traduzir_${c}`),
          }))}
          onChange={(v) => v && salvar({ traduzir_para: v === "nao" ? "" : v })}
        />
      </SettingContainer>
    </SettingsGroup>
  );
};
