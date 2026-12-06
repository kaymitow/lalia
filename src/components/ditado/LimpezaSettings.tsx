import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import type { Limpeza } from "@/bindings";
import { SettingsGroup } from "../ui/SettingsGroup";
import { SettingContainer } from "../ui/SettingContainer";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { Select } from "../ui/Select";
import { Input } from "../ui/Input";
import { Button } from "../ui/Button";
import { ShortcutInput } from "../settings/ShortcutInput";
import { useDitado } from "./useDitado";
import { IaLocalSettings } from "./IaLocalSettings";
import { DicaUso } from "@/components/ui/DicaUso";

const NIVEIS: Limpeza[] = ["nenhuma", "leve", "media"];
// Segundos de silêncio até parar a gravação; 0 desliga.
const SILENCIOS = [0, 30, 60, 120];
// ouvir o ditado: "nao", "antes" ou "depois" (a chave de tradução é o sufixo de OUVIR_NOME).
// "Traduzir todo ditado para": "nao" é desligado (salvo como vazio); o resto é o código do idioma.
const TRADUZIR = ["nao", "en", "es", "fr", "it", "de", "pt"];

const OUVIR = ["nao", "antes", "depois"];
const OUVIR_NOME: Record<string, string> = {
  nao: "Nao",
  antes: "Antes",
  depois: "Depois",
};

export const LimpezaSettings: React.FC = () => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  const [temChave, setTemChave] = useState(false);
  const [chave, setChave] = useState("");
  const [modelos, setModelos] = useState<string[]>([]);
  const [teste, setTeste] = useState<string | null>(null);
  const [pastaNotas, setPastaNotas] = useState("");
  // "Testar a IA" (uma frase, resposta e tempo) e o estado: pronta, carregando ou desligada.
  const [testeIa, setTesteIa] = useState<string | null>(null);
  const [testandoIa, setTestandoIa] = useState(false);
  const [estadoIa, setEstadoIa] = useState<string | null>(null);

  useEffect(() => {
    commands.ditadoChaveExiste().then(setTemChave);
    commands.ditadoNotasPasta().then(setPastaNotas);
  }, []);

  useEffect(() => {
    commands.ditadoIaEstado().then(setEstadoIa);
  }, [ditado?.ia_modelo, ditado?.ia_lalia, ditado?.ia_local_modelo]);

  if (!ditado) return null;

  const testarIa = async () => {
    setTestandoIa(true);
    setTesteIa(null);
    const r = await commands.ditadoTestarIa();
    setTestandoIa(false);
    if (r.status === "ok") {
      setTesteIa(
        t("lalia.ditado.ia.testeIaOk", {
          resposta: r.data.resposta,
          segundos: (r.data.ms / 1000).toFixed(1),
        }),
      );
    } else {
      setTesteIa(t("lalia.ditado.ia.testeIaFalhou", { erro: r.error }));
    }
    commands.ditadoIaEstado().then(setEstadoIa);
  };

  const testar = async () => {
    setTeste(t("lalia.ditado.limpeza.testando"));
    const r = await commands.ditadoIaModelos();
    if (r.status === "ok") {
      setModelos(r.data);
      setTeste(t("lalia.ditado.limpeza.testeOk", { n: r.data.length }));
    } else {
      setTeste(t("lalia.ditado.limpeza.testeFalhou", { erro: r.error }));
    }
  };

  const guardarChave = async (valor: string) => {
    const r = await commands.ditadoChaveDefinir(valor);
    if (r.status === "ok") {
      setTemChave(valor.trim() !== "");
      setChave("");
    }
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <DicaUso id="ouvirAntes" passos={3} />
      <SettingsGroup
        title={t("lalia.ditado.limpeza.titulo")}
        description={t("lalia.ditado.limpeza.descricao")}
      >
        <SettingContainer
          title={t("lalia.ditado.limpeza.nivel")}
          description={t(`lalia.ditado.limpeza.${ditado.limpeza}Descricao`)}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={ditado.limpeza}
            options={NIVEIS.map((n) => ({
              value: n,
              label: t(`lalia.ditado.limpeza.${n}`),
            }))}
            onChange={(v) => v && salvar({ limpeza: v as Limpeza })}
          />
        </SettingContainer>
        <ToggleSwitch
          checked={ditado.comandos_voz}
          onChange={(v) => salvar({ comandos_voz: v })}
          label={t("lalia.ditado.limpeza.comandos")}
          description={t("lalia.ditado.limpeza.comandosDescricao")}
          grouped={true}
        />
        {/* ouvir o ditado: nada, antes de colar (espera "cola") ou depois de colar. */}
        <SettingContainer
          title={t("lalia.ditado.limpeza.ouvir")}
          description={t("lalia.ditado.limpeza.ouvirDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={ditado.ouvir_ditado}
            options={OUVIR.map((o) => ({
              value: o,
              label: t(`lalia.ditado.limpeza.ouvir${OUVIR_NOME[o]}`),
            }))}
            onChange={(v) => v && salvar({ ouvir_ditado: v })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.ditado.limpeza.traduzir")}
          description={t("lalia.ditado.limpeza.traduzirDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={ditado.traduzir_para || "nao"}
            options={TRADUZIR.map((c) => ({
              value: c,
              label: t(`lalia.ditado.limpeza.traduzir_${c}`),
            }))}
            onChange={(v) =>
              v && salvar({ traduzir_para: v === "nao" ? "" : v })
            }
          />
        </SettingContainer>
        <ToggleSwitch
          checked={ditado.previa_ao_vivo}
          onChange={(v) => salvar({ previa_ao_vivo: v })}
          label={t("lalia.ditado.limpeza.previaAoVivo")}
          description={t("lalia.ditado.limpeza.previaAoVivoDescricao")}
          grouped={true}
        />
        <SettingContainer
          title={t("lalia.ditado.limpeza.pararSilencio")}
          description={t("lalia.ditado.limpeza.pararSilencioDescricao")}
          grouped={true}
        >
          <Select
            className="min-w-48"
            value={String(ditado.parar_silencio_seg)}
            options={SILENCIOS.map((s) => ({
              value: String(s),
              label: t(
                s === 0
                  ? "lalia.ditado.limpeza.silencioDesligado"
                  : s < 60
                    ? "lalia.ditado.limpeza.silencioSegundos"
                    : "lalia.ditado.limpeza.silencioMinutos",
                { n: s < 60 ? s : s / 60 },
              ),
            }))}
            onChange={(v) => v && salvar({ parar_silencio_seg: Number(v) })}
          />
        </SettingContainer>
      </SettingsGroup>

      <IaLocalSettings />

      <SettingsGroup
        title={t("lalia.ditado.ia.titulo")}
        description={t("lalia.ditado.ia.descricao")}
      >
        <SettingContainer
          title={t("lalia.ditado.ia.url")}
          description={t("lalia.ditado.ia.urlDescricao")}
          grouped={true}
        >
          <Input
            className="min-w-72"
            defaultValue={ditado.ia_url}
            onBlur={(e) => salvar({ ia_url: e.target.value.trim() })}
          />
        </SettingContainer>
        <SettingContainer
          title={t("lalia.ditado.ia.modelo")}
          description={t("lalia.ditado.ia.modeloDescricao")}
          grouped={true}
        >
          {modelos.length > 0 ? (
            <Select
              className="min-w-72"
              value={ditado.ia_modelo || null}
              options={modelos.map((m) => ({ value: m, label: m }))}
              onChange={(v) => v && salvar({ ia_modelo: v })}
            />
          ) : (
            <Input
              className="min-w-72"
              defaultValue={ditado.ia_modelo}
              placeholder="qwen2.5:7b"
              onBlur={(e) => salvar({ ia_modelo: e.target.value.trim() })}
            />
          )}
        </SettingContainer>
        <SettingContainer
          title={t("lalia.ditado.ia.chave")}
          description={t("lalia.ditado.ia.chaveDescricao")}
          grouped={true}
        >
          <div className="flex items-center gap-2">
            <Input
              type="password"
              autoComplete="off"
              className="min-w-56"
              value={chave}
              placeholder={
                temChave
                  ? t("lalia.ditado.ia.chaveGuardada")
                  : t("lalia.ditado.ia.chaveVazia")
              }
              onChange={(e) => setChave(e.target.value)}
            />
            <Button
              size="sm"
              disabled={!chave.trim()}
              onClick={() => guardarChave(chave)}
            >
              {t("lalia.ditado.ia.guardar")}
            </Button>
            {temChave && (
              <Button
                size="sm"
                variant="danger-ghost"
                onClick={() => guardarChave("")}
              >
                {t("lalia.ditado.remover")}
              </Button>
            )}
          </div>
        </SettingContainer>
        <div className="flex items-center gap-3 px-4 py-3">
          <Button variant="secondary" size="sm" onClick={testar}>
            {t("lalia.ditado.ia.testar")}
          </Button>
          {teste && <span className="text-sm text-ink-2">{teste}</span>}
        </div>
        <div className="flex flex-wrap items-center gap-3 px-4 py-3">
          <Button
            variant="secondary"
            size="sm"
            onClick={testarIa}
            disabled={testandoIa}
          >
            {t("lalia.ditado.ia.testarIa")}
          </Button>
          {estadoIa && (
            <span className="text-sm text-ink-2">
              {t(`lalia.ditado.ia.estado.${estadoIa}`)}
            </span>
          )}
          {testandoIa && (
            <span className="text-sm text-ink-2">
              {t("lalia.ditado.ia.testandoIa")}
            </span>
          )}
          {testeIa && <span className="text-sm text-ink-2">{testeIa}</span>}
        </div>
      </SettingsGroup>

      <SettingsGroup title={t("lalia.ditado.atalhos.titulo")}>
        <ShortcutInput shortcutId="lalia_colar_cru" grouped={true} />
        <SettingContainer
          title={t("lalia.ditado.atalhos.pastaNotas")}
          description={t("lalia.ditado.atalhos.pastaNotasDescricao")}
          grouped={true}
          layout="stacked"
        >
          <div className="flex items-center gap-2">
            <code className="min-w-0 flex-1 truncate text-xs text-ink-2">
              {pastaNotas}
            </code>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => commands.ditadoAbrirPasta(pastaNotas)}
            >
              {t("lalia.ditado.abrirPasta")}
            </Button>
          </div>
        </SettingContainer>
        <ToggleSwitch
          checked={ditado.organizar_notas_ia}
          onChange={(v) => salvar({ organizar_notas_ia: v })}
          label={t("lalia.ditado.notas.organizar")}
          description={t("lalia.ditado.notas.organizarDescricao")}
          grouped={true}
        />
      </SettingsGroup>
    </div>
  );
};
