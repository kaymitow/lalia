// tela Aparência: tema, cor de destaque, contraste, fonte, tamanho, densidade e a pílula.
import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../ui/SettingsGroup";
import { SettingContainer } from "../ui/SettingContainer";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { Select } from "../ui/Select";
import { ShowOverlay } from "../settings/ShowOverlay";
import { ThemeSelector } from "../settings/ThemeSelector";
import { useSettings } from "@/hooks/useSettings";
import type { AparenciaConfig } from "@/bindings";
import { DESTAQUES, PADRAO_APARENCIA } from "@/lib/utils/aparencia";
import { AnimacaoPreview } from "../overlay/AnimacaoPreview";
import { ANIMACAO_PADRAO, eAnimacao } from "../overlay/animacoes";

const FONTES = ["padrao", "legivel", "serifada"];
const TAMANHOS = ["pequeno", "normal", "grande"];
const DENSIDADES = ["confortavel", "compacta"];
const TAMANHOS_PILULA = ["pequena", "normal", "grande"];

export const AparenciaSettings: React.FC = () => {
  const { t } = useTranslation();
  const { settings, updateSetting } = useSettings();
  const atual: AparenciaConfig = {
    ...PADRAO_APARENCIA,
    ...settings?.aparencia,
  };
  const salvar = (parte: Partial<AparenciaConfig>) =>
    updateSetting("aparencia", { ...atual, ...parte });
  const opcoes = (ids: readonly string[], prefixo: string) =>
    ids.map((id) => ({ value: id, label: t(`${prefixo}.${id}`) }));

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup
        title={t("lalia.aparencia.tema.titulo")}
        description={t("lalia.aparencia.tema.descricao")}
      >
        <ThemeSelector grouped={true} />
        <ToggleSwitch
          checked={atual.contraste}
          onChange={(v) => salvar({ contraste: v })}
          label={t("lalia.aparencia.tema.contraste")}
          description={t("lalia.aparencia.tema.contrasteDescricao")}
          grouped={true}
        />
        <SettingContainer
          title={t("lalia.aparencia.tema.destaque")}
          description={t("lalia.aparencia.tema.destaqueDescricao")}
          grouped={true}
        >
          <div
            role="radiogroup"
            aria-label={t("lalia.aparencia.tema.destaque")}
            className="flex gap-2"
          >
            {Object.entries(DESTAQUES).map(([id, cor]) => (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={atual.destaque === id}
                aria-label={t(`lalia.aparencia.tema.cores.${id}`)}
                title={t(`lalia.aparencia.tema.cores.${id}`)}
                onClick={() => salvar({ destaque: id })}
                style={{ backgroundColor: cor }}
                className={`h-7 w-7 cursor-pointer rounded-full border-2 ${
                  atual.destaque === id ? "border-text" : "border-transparent"
                }`}
              />
            ))}
          </div>
        </SettingContainer>
      </SettingsGroup>

      <SettingsGroup
        title={t("lalia.aparencia.texto.titulo")}
        description={t("lalia.aparencia.texto.descricao")}
      >
        <SettingContainer
          title={t("lalia.aparencia.texto.fonte")}
          description={t("lalia.aparencia.texto.fonteDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={atual.fonte}
            options={opcoes(FONTES, "lalia.aparencia.texto.fontes")}
            onChange={(v) => v && salvar({ fonte: v })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.aparencia.texto.tamanho")}
          description={t("lalia.aparencia.texto.tamanhoDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={atual.tamanho}
            options={opcoes(TAMANHOS, "lalia.aparencia.texto.tamanhos")}
            onChange={(v) => v && salvar({ tamanho: v })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.aparencia.texto.densidade")}
          description={t("lalia.aparencia.texto.densidadeDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={atual.densidade}
            options={opcoes(DENSIDADES, "lalia.aparencia.texto.densidades")}
            onChange={(v) => v && salvar({ densidade: v })}
          />
        </SettingContainer>
      </SettingsGroup>

      <SettingsGroup
        title={t("lalia.aparencia.pilula.titulo")}
        description={t("lalia.aparencia.pilula.descricao")}
      >
        <SettingContainer
          title={t("lalia.aparencia.pilula.animacao")}
          description={t("lalia.aparencia.pilula.animacaoDescricao")}
          grouped={true}
          layout="stacked"
        >
          <AnimacaoPreview
            animacao={
              eAnimacao(atual.animacao_pilula)
                ? atual.animacao_pilula
                : ANIMACAO_PADRAO
            }
            onChange={(id) => salvar({ animacao_pilula: id })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.aparencia.pilula.tamanho")}
          description={t("lalia.aparencia.pilula.tamanhoDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={atual.pilula_tamanho}
            options={opcoes(TAMANHOS_PILULA, "lalia.aparencia.pilula.tamanhos")}
            onChange={(v) => v && salvar({ pilula_tamanho: v })}
          />
        </SettingContainer>
        <ShowOverlay descriptionMode="tooltip" grouped={true} />
      </SettingsGroup>
    </div>
  );
};
