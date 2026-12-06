// tela "Lia agente": ferramentas por grupo, revisão com IA, memória e atalhos de voz.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type AgenteConfig, type AtalhoUi } from "@/bindings";
import { Button } from "../ui/Button";
import { Dropdown } from "../ui/Dropdown";
import { Input } from "../ui/Input";
import { SettingContainer } from "../ui/SettingContainer";
import { SettingsGroup } from "../ui/SettingsGroup";
import { Textarea } from "../ui/Textarea";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { DicaUso } from "@/components/ui/DicaUso";

type Grupo = "texto" | "tela" | "pc" | "memoria" | "atalhos_ativos";
const GRUPOS: { chave: Grupo; id: string }[] = [
  { chave: "texto", id: "Texto" },
  { chave: "tela", id: "Tela" },
  { chave: "pc", id: "Pc" },
  { chave: "memoria", id: "Memoria" },
  { chave: "atalhos_ativos", id: "Atalhos" },
];

export const LiaSettings: React.FC = () => {
  const { t } = useTranslation();
  const [config, setConfig] = useState<AgenteConfig | null>(null);
  const [memoria, setMemoria] = useState<string[]>([]);
  const [atalhos, setAtalhos] = useState<AtalhoUi[]>([]);
  const [aviso, setAviso] = useState<string | null>(null);

  useEffect(() => {
    commands.agenteObterConfig().then((c) => {
      setConfig(c);
      setAtalhos(c.atalhos);
    });
    commands.agenteMemoria().then(setMemoria);
  }, []);

  if (!config) return null;

  const salvar = async (parcial: Partial<AgenteConfig> = {}) => {
    const nova = { ...config, ...parcial };
    setConfig(nova);
    const r = await commands.agenteSalvarConfig(nova);
    if (r.status === "ok") {
      // O backend zera a confirmação de atalho que mudou: relê para mostrar o estado certo.
      const c = await commands.agenteObterConfig();
      setConfig(c);
      setAtalhos(c.atalhos);
      setAviso(t("lalia.lia.salvo"));
    } else {
      setAviso(t("lalia.lia.erroSalvar", { motivo: r.error }));
    }
  };

  const apagar = async (fato: string) => {
    const r = await commands.agenteMemoriaApagar(fato);
    if (r.status === "ok") setMemoria(r.data);
  };

  const limpar = async () => {
    const r = await commands.agenteMemoriaLimpar();
    if (r.status === "ok") setMemoria([]);
  };

  const mudarAtalho = (i: number, parcial: Partial<AtalhoUi>) =>
    setAtalhos(atalhos.map((a, j) => (j === i ? { ...a, ...parcial } : a)));

  return (
    <div className="space-y-3">
      <DicaUso id="liaAgente" passos={4} />
      <SettingsGroup
        title={t("lalia.lia.titulo")}
        description={t("lalia.lia.descricao")}
      >
        {GRUPOS.map((g) => (
          <ToggleSwitch
            key={g.chave}
            checked={config[g.chave]}
            onChange={(v) => salvar({ [g.chave]: v })}
            label={t(`lalia.lia.grupo${g.id}`)}
            description={t(`lalia.lia.grupo${g.id}Dica`)}
            grouped
          />
        ))}
        <ToggleSwitch
          checked={config.nao_perguntar_simples}
          onChange={(v) => salvar({ nao_perguntar_simples: v })}
          label={t("lalia.lia.naoPerguntar")}
          description={t("lalia.lia.naoPerguntarDica")}
          grouped
        />
        <SettingContainer
          title={t("lalia.lia.musicaPadrao")}
          description={t("lalia.lia.musicaPadraoDica")}
          grouped
        >
          <Dropdown
            selectedValue={config.musica_padrao}
            onSelect={(v) => salvar({ musica_padrao: v })}
            options={[
              { value: "spotify", label: "Spotify" },
              { value: "youtube", label: "YouTube" },
            ]}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.lia.revisao")}
          description={t("lalia.lia.revisaoDica")}
          grouped
        >
          <Dropdown
            selectedValue={config.revisao_ia}
            onSelect={(v) => salvar({ revisao_ia: v })}
            options={[
              { value: "", label: t("lalia.lia.revisaoDesligada") },
              { value: "leve", label: t("lalia.lia.revisaoLeve") },
              { value: "profundo", label: t("lalia.lia.revisaoProfunda") },
            ]}
          />
        </SettingContainer>
        {aviso && <p className="px-5 pb-2 text-sm text-ink-2">{aviso}</p>}
      </SettingsGroup>

      <SettingsGroup
        title={t("lalia.lia.memoria")}
        description={t("lalia.lia.memoriaDica")}
      >
        <div className="space-y-2 px-5 pb-3">
          {memoria.length === 0 && (
            <p className="text-sm text-ink-2">{t("lalia.lia.memoriaVazia")}</p>
          )}
          {memoria.map((f) => (
            <div key={f} className="flex items-center gap-2 text-sm">
              <span className="min-w-0 flex-1">{f}</span>
              <Button size="sm" variant="ghost" onClick={() => apagar(f)}>
                {t("lalia.lia.apagar")}
              </Button>
            </div>
          ))}
          {memoria.length > 0 && (
            <Button size="sm" variant="secondary" onClick={limpar}>
              {t("lalia.lia.apagarTudo")}
            </Button>
          )}
        </div>
      </SettingsGroup>

      <SettingsGroup
        title={t("lalia.lia.atalhos")}
        description={t("lalia.lia.atalhosDica")}
      >
        <div className="space-y-4 px-5 pb-3">
          {atalhos.length === 0 && (
            <p className="text-sm text-ink-2">{t("lalia.lia.atalhosVazio")}</p>
          )}
          {atalhos.map((a, i) => (
            <div
              key={i}
              className="space-y-2 rounded-lg border border-line p-3"
            >
              <Input
                value={a.gatilho}
                maxLength={60}
                placeholder={t("lalia.lia.gatilho")}
                onChange={(e) => mudarAtalho(i, { gatilho: e.target.value })}
              />
              <Textarea
                value={a.passos.join("\n")}
                rows={3}
                placeholder={t("lalia.lia.passos")}
                onChange={(e) =>
                  mudarAtalho(i, { passos: e.target.value.split("\n") })
                }
              />
              <div className="flex items-center gap-2 text-xs text-ink-3">
                <span className="flex-1">
                  {a.confirmado
                    ? t("lalia.lia.confirmado")
                    : t("lalia.lia.pedeConfirmar")}
                </span>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    const resto = atalhos.filter((_, j) => j !== i);
                    setAtalhos(resto);
                    salvar({ atalhos: resto });
                  }}
                >
                  {t("lalia.lia.remover")}
                </Button>
              </div>
            </div>
          ))}
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              variant="secondary"
              onClick={() =>
                setAtalhos([
                  ...atalhos,
                  { gatilho: "", passos: [], confirmado: false },
                ])
              }
            >
              {t("lalia.lia.adicionar")}
            </Button>
            <Button size="sm" onClick={() => salvar({ atalhos })}>
              {t("lalia.lia.salvarAtalhos")}
            </Button>
          </div>
        </div>
      </SettingsGroup>
    </div>
  );
};
