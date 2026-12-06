// seção "Modo Conversa" na tela "Leitor e voz": liga, nomes, pesquisa e fontes.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commands, type ConversaConfig, type FonteUi } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { useEvento } from "../voz/useVoz";
import Badge from "../ui/Badge";
import { Button } from "../ui/Button";
import { Dropdown } from "../ui/Dropdown";
import { Input } from "../ui/Input";
import { SettingContainer } from "../ui/SettingContainer";
import { SettingsGroup } from "../ui/SettingsGroup";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { DicaUso } from "@/components/ui/DicaUso";

// as 10 vozes do motor; "" é a mesma da leitura.
const VOZES_DA_LIA = [
  "F1",
  "F2",
  "F3",
  "F4",
  "F5",
  "M1",
  "M2",
  "M3",
  "M4",
  "M5",
];
const JEITOS = ["equilibrada", "direta", "calorosa"];

export const ConversaSettings: React.FC = () => {
  const { t } = useTranslation();
  const { settings } = useSettings();
  const [config, setConfig] = useState<ConversaConfig | null>(null);
  const [chaveExiste, setChaveExiste] = useState(false);
  const [chave, setChave] = useState("");
  const [fontes, setFontes] = useState<FonteUi[]>([]);
  const [aviso, setAviso] = useState<string | null>(null);
  // A resposta nova chega pelo evento; as fontes guardadas valem até lá.
  const fontesAoVivo = useEvento<FonteUi[] | null>("conversa-fontes", null);
  const listaFontes = fontesAoVivo ?? fontes;

  useEffect(() => {
    commands.conversaObterConfig().then(setConfig);
    commands.conversaChaveBuscaExiste().then(setChaveExiste);
    commands.conversaFontes().then(setFontes);
  }, []);

  if (!config) return null;

  // Mesma regra de `ia::configurada` no backend: o modo precisa de uma IA escolhida.
  const ditado = settings?.ditado;
  const temIa = ditado?.ia_lalia
    ? !!ditado.ia_local_modelo
    : !!ditado?.ia_modelo;
  const pesquisaCompleta = !!config.buscador && chaveExiste;

  const salvar = async (parcial: Partial<ConversaConfig> = {}) => {
    const nova = { ...config, ...parcial };
    setConfig(nova);
    const r = await commands.conversaSalvarConfig(nova);
    setAviso(
      r.status === "ok"
        ? t("lalia.conversa.salvo")
        : t("lalia.conversa.erroSalvar"),
    );
  };

  const guardarChave = async (valor: string) => {
    const r = await commands.conversaGuardarChaveBusca(valor);
    if (r.status === "ok") {
      setChave("");
      setChaveExiste(valor.trim() !== "");
    } else {
      setAviso(t("lalia.conversa.erroSalvar"));
    }
  };

  const abrirFonte = (url: string) => {
    commands.conversaAbrirFonte(url);
  };

  return (
    <div className="space-y-3">
      <DicaUso id="conversaContinua" passos={5} />
      <SettingsGroup
        title={t("lalia.conversa.titulo")}
        description={t("lalia.conversa.descricao")}
      >
        <div className="flex flex-wrap items-center gap-2 px-5">
          <Badge variant="ia">{t("lalia.conversa.precisaIa")}</Badge>
          {!temIa && (
            <span className="text-sm text-ink-2">
              {t("lalia.conversa.semIa")}
            </span>
          )}
        </div>
        <ToggleSwitch
          checked={config.ativo}
          onChange={(v) => salvar({ ativo: v })}
          label={t("lalia.conversa.ativo")}
          description={t("lalia.conversa.dica")}
          grouped
        />
        <ToggleSwitch
          checked={config.interromper_falando}
          onChange={(v) => salvar({ interromper_falando: v })}
          label={t("lalia.conversa.interromper")}
          description={t("lalia.conversa.interromperDica")}
          grouped
        />
        {/* "Ei Lia"; a bandeja também muda, então o valor vem das configurações. */}
        <ToggleSwitch
          checked={config.ativo && !!settings?.conversa?.ei_lia}
          onChange={(v) => commands.eiLiaDefinir(v)}
          disabled={!config.ativo}
          label={t("lalia.conversa.eiLia")}
          description={t("lalia.conversa.eiLiaDica")}
          descriptionMode="inline"
          grouped
        />
        <SettingContainer
          title={t("lalia.conversa.ociosa")}
          description={t("lalia.conversa.ociosaDica")}
          grouped
        >
          <Input
            type="number"
            min={0}
            max={600}
            className="w-24"
            value={config.sessao_ociosa_seg}
            onChange={(e) =>
              setConfig({
                ...config,
                sessao_ociosa_seg: Math.max(0, Number(e.target.value) || 0),
              })
            }
            onBlur={() => salvar()}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.conversa.nomeAssistente")}
          description={t("lalia.conversa.nomeAssistente")}
          grouped
          layout="stacked"
        >
          <Input
            value={config.nome_assistente}
            maxLength={40}
            onChange={(e) =>
              setConfig({ ...config, nome_assistente: e.target.value })
            }
            onBlur={() => salvar()}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.conversa.nomeUsuario")}
          description={t("lalia.conversa.nomeUsuarioAjuda")}
          grouped
          layout="stacked"
        >
          <Input
            value={config.nome_usuario}
            maxLength={40}
            onChange={(e) =>
              setConfig({ ...config, nome_usuario: e.target.value })
            }
            onBlur={() => salvar()}
          />
        </SettingContainer>
        {/* voz e jeito da Lia. */}
        <SettingContainer
          title={t("lalia.conversa.voz")}
          description={t("lalia.conversa.vozDica")}
          grouped
        >
          <div className="flex items-center gap-2">
            <Dropdown
              selectedValue={config.voz}
              onSelect={(v) => salvar({ voz: v })}
              options={[
                { value: "", label: t("lalia.conversa.vozDaLeitura") },
                ...VOZES_DA_LIA.map((id) => ({
                  value: id,
                  label: `${t(`lalia.voz.leitor.voz.genero.${id.charAt(0)}`)} ${id.slice(1)}`,
                })),
              ]}
            />
            <Button
              size="sm"
              variant="secondary"
              onClick={() => commands.conversaOuvirVoz()}
            >
              {t("lalia.conversa.vozOuvir")}
            </Button>
          </div>
        </SettingContainer>
        <SettingContainer
          title={t("lalia.conversa.jeito")}
          description={t("lalia.conversa.jeitoDica")}
          grouped
        >
          <Dropdown
            selectedValue={config.jeito}
            onSelect={(v) => salvar({ jeito: v })}
            options={JEITOS.map((j) => ({
              value: j,
              label: t(`lalia.conversa.jeitos.${j}`),
            }))}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.conversa.buscador")}
          description={t("lalia.conversa.aviso")}
          grouped
        >
          <Dropdown
            selectedValue={config.buscador}
            onSelect={(v) => salvar({ buscador: v })}
            options={[
              { value: "", label: t("lalia.conversa.buscadorNenhum") },
              { value: "brave", label: t("lalia.conversa.buscadorBrave") },
              { value: "tavily", label: t("lalia.conversa.buscadorTavily") },
            ]}
          />
        </SettingContainer>
        {config.buscador && (
          <SettingContainer
            title={t("lalia.conversa.chave")}
            description={t("lalia.conversa.aviso")}
            grouped
            layout="stacked"
          >
            <div className="space-y-2">
              {config.buscador === "tavily" && (
                <div className="space-y-2">
                  <p className="text-sm text-ink-2">
                    {t("lalia.conversa.tavilyPassos")}
                  </p>
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => openUrl("https://app.tavily.com")}
                  >
                    {t("lalia.conversa.tavilyAbrir")}
                  </Button>
                </div>
              )}
              <p className="text-sm text-ink-2">
                {chaveExiste
                  ? t("lalia.conversa.chaveSalva")
                  : t("lalia.conversa.chaveVazia")}
              </p>
              <div className="flex gap-2">
                <Input
                  type="password"
                  value={chave}
                  autoComplete="off"
                  onChange={(e) => setChave(e.target.value)}
                />
                <Button
                  size="sm"
                  disabled={!chave.trim()}
                  onClick={() => guardarChave(chave)}
                >
                  {t("lalia.conversa.chaveSalvar")}
                </Button>
                {chaveExiste && (
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => guardarChave("")}
                  >
                    {t("lalia.conversa.chaveApagar")}
                  </Button>
                )}
              </div>
            </div>
          </SettingContainer>
        )}
        {!pesquisaCompleta && (
          <p className="px-5 text-sm text-ink-2">
            {t("lalia.conversa.pesquisaLimitada")}
          </p>
        )}
        <SettingContainer
          title={t("lalia.conversa.fontes")}
          description={t("lalia.conversa.fontes")}
          grouped
          layout="stacked"
        >
          <div className="space-y-2">
            {listaFontes.length === 0 && (
              <p className="text-sm text-ink-2">
                {t("lalia.conversa.semFontes")}
              </p>
            )}
            {listaFontes.map((f) => (
              <div key={f.url} className="flex items-center gap-2 text-sm">
                <span className="min-w-0 flex-1 truncate">{f.titulo}</span>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => abrirFonte(f.url)}
                >
                  {t("lalia.conversa.abrirFonte")}
                </Button>
              </div>
            ))}
          </div>
        </SettingContainer>
        <div className="px-5 pb-3">
          <Button
            size="sm"
            variant="secondary"
            onClick={() => commands.conversaNova().then(() => setFontes([]))}
          >
            {t("lalia.conversa.novaConversa")}
          </Button>
          {aviso && <span className="ml-3 text-sm text-ink-2">{aviso}</span>}
        </div>
      </SettingsGroup>
    </div>
  );
};
