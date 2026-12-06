// tela "Leitor e voz": motor, leitura, mini-player, voz e dicionário de fala.
import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { Check, Play } from "lucide-react";
import { commands, type EstadoLeitor, type EstadoMotor } from "@/bindings";
import { Button } from "../ui/Button";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { SettingsGroup } from "../ui/SettingsGroup";
import { Slider } from "../ui/Slider";
import { Textarea } from "../ui/Textarea";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { ShortcutInput } from "../settings/ShortcutInput";
import { useEvento, useVozConfig } from "./useVoz";
import { FilaOuvir } from "./FilaOuvir";
import { useSettings } from "@/hooks/useSettings";
import { DicaUso } from "@/components/ui/DicaUso";

interface Progresso {
  etapa: string;
  baixado: number;
  total: number;
  erro: string | null;
}

const PARADO: EstadoLeitor = {
  estado: "parado",
  atual: 0,
  total: 0,
  erro: null,
};

const mb = (n: number) => Math.round(n / 1048576);

export const LeitorSettings: React.FC = () => {
  const { t } = useTranslation();
  const { config, salvar, erro } = useVozConfig();
  const { settings, updateSetting } = useSettings();
  const [motor, setMotor] = useState<EstadoMotor | null>(null);
  const [texto, setTexto] = useState("");
  const [erroFila, setErroFila] = useState<string | null>(null);
  const progresso = useEvento<Progresso | null>("voz-progresso", null);
  const leitor = useEvento<EstadoLeitor>("voz-leitor", PARADO);

  const atualizarMotor = useCallback(
    () => commands.vozEstadoMotor().then(setMotor),
    [],
  );
  useEffect(() => {
    atualizarMotor();
  }, [atualizarMotor, progresso?.etapa, config?.pasta, config?.backend]);

  if (!config) return null;

  const pronto = motor?.motor_ok && motor?.modelo_ok;
  const baixando =
    motor?.baixando ||
    (progresso && progresso.etapa !== "pronto" && progresso.etapa !== "erro");
  const pct =
    progresso && progresso.total > 0
      ? Math.round((100 * progresso.baixado) / progresso.total)
      : 0;
  const lendo = leitor.estado === "lendo" || leitor.estado === "sintetizando";

  // Id salvo que o motor não conhece cai na primeira voz, como no backend.
  const vozes = motor?.vozes ?? [];
  const vozAtiva = vozes.some((v) => v.id === config.voz)
    ? config.voz
    : vozes[0]?.id;
  const rotulo = (id: string) =>
    `${t(`lalia.voz.leitor.voz.genero.${id.charAt(0)}`)} ${id.slice(1)}`;
  // Ouvir escolhe a voz do card e lê a frase de amostra pelo caminho de leitura.
  const ouvir = async (id: string) => {
    if (id !== vozAtiva) await salvar({ voz: id });
    await commands.vozLer(t("lalia.voz.leitor.voz.amostra"));
  };

  // A tela da fila recarrega sozinha pelo evento `fila-ouvir` do app.
  const guardarNaFila = async (conteudo: string) => {
    const r = await commands.filaOuvirAdicionar("", conteudo, null);
    setErroFila(r.status === "error" ? r.error : null);
  };

  const escolherPasta = async () => {
    const p = await open({ directory: true });
    if (typeof p === "string") salvar({ pasta: p });
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <DicaUso id="revisao" passos={4} />
      <SettingsGroup
        title={t("lalia.voz.leitor.motor.titulo")}
        description={t("lalia.voz.leitor.motor.descricao")}
      >
        <SettingContainer
          title={t("lalia.voz.leitor.motor.estado")}
          description={t("lalia.voz.leitor.motor.estadoDescricao")}
          grouped
          layout="stacked"
        >
          <div className="space-y-2 text-sm">
            <p>
              {pronto
                ? t("lalia.voz.leitor.motor.pronto", {
                    backend: motor?.backend,
                  })
                : motor && !motor.plataforma_ok
                  ? t("lalia.voz.leitor.motor.semPlataforma")
                  : t("lalia.voz.leitor.motor.faltando")}
            </p>
            {baixando && (
              <div className="space-y-1">
                <div className="h-2 w-full rounded bg-wash">
                  <div
                    className="h-2 rounded bg-logo-primary"
                    style={{ width: `${pct}%` }}
                  />
                </div>
                <p className="text-ink-2">
                  {t(
                    `lalia.voz.leitor.motor.etapa.${progresso?.etapa ?? "motor"}`,
                    {
                      baixado: mb(progresso?.baixado ?? 0),
                      total: mb(progresso?.total ?? 0),
                    },
                  )}
                </p>
              </div>
            )}
            {progresso?.erro && <p className="text-error">{progresso.erro}</p>}
            <div className="flex gap-2">
              {!pronto && !baixando && (
                <Button
                  size="sm"
                  onClick={() => commands.vozBaixar().then(atualizarMotor)}
                >
                  {t("lalia.voz.leitor.motor.baixar")}
                </Button>
              )}
              {baixando && (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => commands.vozCancelarDownload()}
                >
                  {t("lalia.voz.leitor.motor.cancelar")}
                </Button>
              )}
            </div>
          </div>
        </SettingContainer>
        <SettingContainer
          title={t("lalia.voz.leitor.motor.pasta")}
          description={t("lalia.voz.leitor.motor.pastaDescricao")}
          grouped
          layout="stacked"
        >
          <div className="flex items-center gap-2">
            <code className="min-w-0 flex-1 truncate text-xs">
              {motor?.pasta}
            </code>
            <Button size="sm" variant="secondary" onClick={escolherPasta}>
              {t("lalia.voz.leitor.motor.escolher")}
            </Button>
            {config.pasta && (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => salvar({ pasta: null })}
              >
                {t("lalia.voz.leitor.motor.padrao")}
              </Button>
            )}
          </div>
        </SettingContainer>
        <SettingContainer
          title={t("lalia.voz.leitor.motor.backend")}
          description={t("lalia.voz.leitor.motor.backendDescricao")}
          grouped
        >
          <Dropdown
            selectedValue={config.backend}
            onSelect={(v) => salvar({ backend: v })}
            options={["auto", "cpu", "vulkan"].map((v) => ({
              value: v,
              label: t(`lalia.voz.leitor.motor.backends.${v}`),
            }))}
          />
        </SettingContainer>
        <Slider
          value={config.ociosidade_min}
          onChange={(v) => salvar({ ociosidade_min: Math.round(v) })}
          min={0}
          max={30}
          step={1}
          label={t("lalia.voz.leitor.motor.ociosidade")}
          description={t("lalia.voz.leitor.motor.ociosidadeDescricao")}
          grouped
          formatValue={(v) =>
            v === 0
              ? t("lalia.voz.leitor.motor.nunca")
              : t("lalia.voz.leitor.motor.minutos", { n: v })
          }
        />
      </SettingsGroup>

      <SettingsGroup
        title={t("lalia.voz.leitor.ler.titulo")}
        description={t("lalia.voz.leitor.ler.descricao")}
      >
        <div className="space-y-3 px-5 py-3">
          <Textarea
            className="w-full"
            value={texto}
            onChange={(e) => setTexto(e.target.value)}
            placeholder={t("lalia.voz.leitor.ler.placeholder")}
          />
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              disabled={!texto.trim() || !pronto}
              onClick={() => commands.vozLer(texto)}
            >
              {t("lalia.voz.leitor.ler.ler")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={!pronto}
              onClick={() => commands.vozLerSelecao()}
            >
              {t("lalia.voz.leitor.ler.selecao")}
            </Button>
            {/* "Ouvir depois": guarda o texto digitado na fila. A seleção de outro
                app vai pela fala "guarda para ouvir depois" (daqui, a seleção seria a da Lalia). */}
            {config.ouvir_depois && (
              <Button
                size="sm"
                variant="secondary"
                disabled={!texto.trim()}
                onClick={() => guardarNaFila(texto)}
              >
                {t("lalia.voz.leitor.ler.guardar")}
              </Button>
            )}
          </div>
          {/* os dois recursos da rodada 3 podem ser desligados. */}
          <ToggleSwitch
            checked={config.ouvir_depois}
            onChange={(v) => salvar({ ouvir_depois: v })}
            label={t("lalia.voz.leitor.ler.ouvirDepois")}
            description={t("lalia.voz.leitor.ler.ouvirDepoisDescricao")}
          />
          <ToggleSwitch
            checked={config.revisao}
            onChange={(v) => salvar({ revisao: v })}
            label={t("lalia.voz.leitor.ler.revisao")}
            description={t("lalia.voz.leitor.ler.revisaoDescricao")}
          />
          {/* resumo antes de ler: desligado por padrão; sem IA configurada lê direto. */}
          <ToggleSwitch
            checked={config.resumir_antes ?? false}
            onChange={(v) => salvar({ resumir_antes: v })}
            label={t("lalia.voz.leitor.ler.resumirAntes")}
            description={t("lalia.voz.leitor.ler.resumirDescricao")}
          />
          <div
            className="flex flex-wrap items-center gap-2 rounded-lg border border-line p-3"
            role="group"
            aria-label={t("lalia.voz.leitor.player.titulo")}
          >
            <span className="min-w-24 text-sm">
              {leitor.estado === "erro"
                ? leitor.erro
                : leitor.estado === "sintetizando" && leitor.total === 0
                  ? t("lalia.voz.leitor.ler.resumindo")
                  : t(`lalia.voz.leitor.player.${leitor.estado}`, {
                      atual: leitor.atual,
                      total: leitor.total,
                    })}
            </span>
            {leitor.estado === "pausado" ? (
              <Button size="sm" onClick={() => commands.vozRetomar()}>
                {t("lalia.voz.leitor.player.tocar")}
              </Button>
            ) : (
              <Button
                size="sm"
                disabled={!lendo}
                onClick={() => commands.vozPausar()}
              >
                {t("lalia.voz.leitor.player.pausar")}
              </Button>
            )}
            <Button
              size="sm"
              variant="secondary"
              disabled={leitor.estado === "parado"}
              onClick={() => commands.vozParar()}
            >
              {t("lalia.voz.leitor.player.parar")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={!lendo && leitor.estado !== "pausado"}
              onClick={() => commands.vozPular()}
            >
              {t("lalia.voz.leitor.player.pular")}
            </Button>
          </div>
        </div>
        <Slider
          value={config.velocidade}
          onChange={(v) => salvar({ velocidade: Math.round(v * 20) / 20 })}
          min={0.5}
          max={2}
          step={0.05}
          label={t("lalia.voz.leitor.player.velocidade")}
          description={t("lalia.voz.leitor.player.velocidadeDescricao")}
          grouped
          formatValue={(v) => `${v.toFixed(2)}x`}
        />
        <ShortcutInput
          shortcutId="ler_selecao"
          grouped
          descriptionMode="tooltip"
        />
        <ShortcutInput
          shortcutId="parar_leitura"
          grouped
          descriptionMode="tooltip"
        />
        {/* lê a seleção ao abrir o Ctrl + Espaço pela UI Automation (sem tecla). */}
        <ToggleSwitch
          checked={settings?.painel?.ler_selecao_ao_abrir ?? false}
          onChange={(v) => updateSetting("painel", { ler_selecao_ao_abrir: v })}
          label={t("lalia.voz.leitor.ler.selecaoAoAbrir")}
          description={t("lalia.voz.leitor.ler.selecaoAoAbrirDescricao")}
          grouped
        />
      </SettingsGroup>

      <SettingsGroup title={t("lalia.voz.leitor.voz.titulo")}>
        <SettingContainer
          title={t("lalia.voz.leitor.voz.voz")}
          description={t("lalia.voz.leitor.voz.vozDescricao")}
          grouped
          layout="stacked"
        >
          <p className="mb-2 text-sm text-text/70">
            {t("lalia.voz.leitor.voz.todasIncluidas")}
          </p>
          <div
            role="radiogroup"
            aria-label={t("lalia.voz.leitor.voz.voz")}
            className="grid grid-cols-2 gap-2 md:grid-cols-5"
          >
            {vozes.map((v) => {
              const ativa = v.id === vozAtiva;
              return (
                <div
                  key={v.id}
                  className={`flex flex-col gap-2 rounded-lg border p-2 transition-colors ${ativa ? "border-logo-primary bg-logo-primary/10" : "border-line"}`}
                >
                  <button
                    type="button"
                    role="radio"
                    aria-checked={ativa}
                    onClick={() => salvar({ voz: v.id })}
                    className="flex cursor-pointer items-center justify-between text-start text-sm font-medium"
                  >
                    {rotulo(v.id)}
                    {ativa && <Check size={14} className="text-logo-primary" />}
                  </button>
                  <Button
                    size="sm"
                    variant="secondary"
                    disabled={!pronto}
                    onClick={() => ouvir(v.id)}
                    className="flex items-center justify-center gap-1"
                  >
                    <Play size={12} />
                    {t("lalia.voz.leitor.voz.ouvir")}
                  </Button>
                </div>
              );
            })}
          </div>
        </SettingContainer>
        <SettingContainer
          title={t("lalia.voz.leitor.voz.dicionario")}
          description={t("lalia.voz.leitor.voz.dicionarioDescricao")}
          grouped
          layout="stacked"
        >
          <Textarea
            className="w-full"
            defaultValue={config.dicionario}
            onBlur={(e) =>
              e.target.value !== config.dicionario &&
              salvar({ dicionario: e.target.value })
            }
            placeholder={t("lalia.voz.leitor.voz.dicionarioExemplo")}
          />
        </SettingContainer>
      </SettingsGroup>
      {config.ouvir_depois && <FilaOuvir />}
      {(erro || erroFila) && (
        <p className="px-1 text-sm text-error">{erro ?? erroFila}</p>
      )}
    </div>
  );
};
