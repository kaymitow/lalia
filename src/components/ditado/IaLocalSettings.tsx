// IA da Lalia no próprio PC: baixar o motor e um modelo, escolher, remover. Tudo opcional e sob clique.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { commands } from "@/bindings";
import type { EstadoIaLocal, ModeloEstado } from "@/bindings";
import { SettingsGroup } from "../ui/SettingsGroup";
import { SettingContainer } from "../ui/SettingContainer";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { Button } from "../ui/Button";
import { useDitado } from "./useDitado";
import { useEvento } from "../voz/useVoz";

type Progresso = {
  alvo: string;
  etapa: string;
  baixado: number;
  total: number;
  erro: string | null;
};

export const IaLocalSettings: React.FC = () => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  const [estado, setEstado] = useState<EstadoIaLocal | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const progresso = useEvento<Progresso | null>("ia-local-progresso", null);

  const atualizar = () => commands.iaLocalEstado().then(setEstado);

  useEffect(() => {
    atualizar();
  }, []);

  // Ao terminar um download (ou dar erro), relê o que está no disco.
  useEffect(() => {
    if (
      progresso &&
      (progresso.etapa === "pronto" || progresso.etapa === "erro")
    ) {
      atualizar();
      if (progresso.erro) setErro(progresso.erro);
    }
  }, [progresso]);

  if (!ditado || !estado) return null;

  // A pasta é gravada antes do primeiro download, para o servidor achar os arquivos depois.
  const pastaAtual = ditado.ia_local_pasta || estado.pasta;

  const baixar = async (id: string) => {
    setErro(null);
    if (!ditado.ia_local_pasta) await salvar({ ia_local_pasta: estado.pasta });
    // O comando só volta no fim do download: o progresso e o Cancelar aparecem já.
    setEstado((e) => e && { ...e, baixando: true });
    const r = await commands.iaLocalBaixar(id);
    if (r.status === "error") setErro(r.error);
    atualizar();
  };

  const usar = (m: ModeloEstado) =>
    salvar({
      ia_lalia: true,
      ia_local_modelo: m.id,
      ia_local_pasta: pastaAtual,
    });

  const remover = async (m: ModeloEstado) => {
    setErro(null);
    const r = await commands.iaLocalRemover(m.id);
    if (r.status === "error") {
      setErro(r.error);
    } else if (ditado.ia_lalia && ditado.ia_local_modelo === m.id) {
      await salvar({ ia_lalia: false, ia_local_modelo: "" });
    }
    atualizar();
  };

  const escolherPasta = async () => {
    const p = await open({ directory: true, multiple: false });
    if (typeof p === "string") {
      await salvar({ ia_local_pasta: p });
      atualizar();
    }
  };

  const pct =
    progresso && progresso.total > 0
      ? Math.round((progresso.baixado * 100) / progresso.total)
      : 0;
  const emUsoPronto = ditado.ia_lalia && !!ditado.ia_local_modelo;

  return (
    <SettingsGroup
      title={t("lalia.ditado.iaLocal.titulo")}
      description={t("lalia.ditado.iaLocal.descricao")}
    >
      <ToggleSwitch
        checked={ditado.ia_lalia}
        disabled={!ditado.ia_local_modelo}
        onChange={(v) => salvar({ ia_lalia: v })}
        label={t("lalia.ditado.iaLocal.usar")}
        description={t("lalia.ditado.iaLocal.usarDescricao")}
        grouped={true}
      />
      <SettingContainer
        title={t("lalia.ditado.iaLocal.motor", { backend: estado.backend })}
        description={
          estado.motor_ok
            ? t("lalia.ditado.iaLocal.motorOk")
            : t("lalia.ditado.iaLocal.motorFalta")
        }
        grouped={true}
      >
        <span className="text-sm text-ink-2">
          {estado.rodando
            ? t("lalia.ditado.iaLocal.rodando")
            : t("lalia.ditado.iaLocal.parado")}
        </span>
      </SettingContainer>
      <SettingContainer
        title={t("lalia.ditado.iaLocal.pasta")}
        description={t("lalia.ditado.iaLocal.pastaDescricao")}
        grouped={true}
        layout="stacked"
      >
        <div className="flex items-center gap-2">
          <code className="min-w-0 flex-1 truncate text-xs text-ink-2">
            {pastaAtual}
          </code>
          <Button
            variant="secondary"
            size="sm"
            disabled={estado.baixando}
            onClick={escolherPasta}
          >
            {t("lalia.ditado.iaLocal.escolher")}
          </Button>
        </div>
      </SettingContainer>

      {estado.modelos.map((m) => {
        const emUso = emUsoPronto && ditado.ia_local_modelo === m.id;
        return (
          <div key={m.id} className="flex items-start gap-3 px-4 py-3">
            <div className="min-w-0 flex-1">
              <div className="text-sm font-medium">
                {t(`lalia.ditado.iaLocal.modelos.${m.id}.nome`)}
                {m.recomendado && (
                  <span className="ml-2 text-xs text-ink">
                    {t("lalia.ditado.iaLocal.recomendado")}
                  </span>
                )}
              </div>
              <div className="text-xs text-ink-2">
                {t(`lalia.ditado.iaLocal.modelos.${m.id}.descricao`)}
              </div>
              <div className="text-xs text-ink-2">
                {t("lalia.ditado.iaLocal.tamanho", {
                  gb: (m.mb / 1000).toFixed(1),
                })}
                {" · "}
                {t("lalia.ditado.iaLocal.ram", { n: m.ram_gb })}
                {" · "}
                {t("lalia.ditado.iaLocal.licenca", { licenca: m.licenca })}
              </div>
            </div>
            <div className="flex shrink-0 flex-wrap items-center justify-end gap-2">
              {m.baixado ? (
                <>
                  {emUso ? (
                    <span className="text-sm text-ink-2">
                      {t("lalia.ditado.iaLocal.emUso")}
                    </span>
                  ) : (
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={estado.baixando}
                      onClick={() => usar(m)}
                    >
                      {t("lalia.ditado.iaLocal.usarModelo")}
                    </Button>
                  )}
                  <Button
                    variant="danger-ghost"
                    size="sm"
                    disabled={estado.baixando}
                    onClick={() => remover(m)}
                  >
                    {t("lalia.ditado.iaLocal.remover")}
                  </Button>
                </>
              ) : (
                <Button
                  size="sm"
                  disabled={estado.baixando}
                  onClick={() => baixar(m.id)}
                >
                  {t("lalia.ditado.iaLocal.baixar")}
                </Button>
              )}
            </div>
          </div>
        );
      })}

      {estado.baixando && (
        <div className="flex items-center gap-3 px-4 py-3">
          <span className="text-sm text-ink-2">
            {progresso?.etapa === "conferindo"
              ? t("lalia.ditado.iaLocal.conferindo")
              : t("lalia.ditado.iaLocal.baixando", { pct })}
          </span>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => commands.iaLocalCancelar()}
          >
            {t("lalia.ditado.iaLocal.cancelar")}
          </Button>
        </div>
      )}
      {erro && (
        <div className="px-4 py-3 text-sm text-error">
          {t("lalia.ditado.iaLocal.erro", { erro })}
        </div>
      )}
    </SettingsGroup>
  );
};
