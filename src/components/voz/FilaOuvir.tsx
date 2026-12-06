// "Ouvir depois": a fila de textos, tocada em sequência como um podcast, com a
// frase em que cada item parou. Quem segue para o próximo é o app (voz/fila_ouvir.rs), com esta
// tela aberta ou não; ela só mostra a fila e recarrega no evento `fila-ouvir`.
import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { commands, type EstadoLeitor, type ItemFila } from "@/bindings";
import { Button } from "../ui/Button";
import { SettingsGroup } from "../ui/SettingsGroup";
import { useEvento } from "./useVoz";
import { DicaUso } from "@/components/ui/DicaUso";

const PARADO: EstadoLeitor = {
  estado: "parado",
  atual: 0,
  total: 0,
  erro: null,
};

export const FilaOuvir: React.FC = () => {
  const { t } = useTranslation();
  const [itens, setItens] = useState<ItemFila[]>([]);
  // Item que o app está tocando (o app segue a fila sozinho e avisa em `fila-ouvir`).
  const [tocando, setTocando] = useState<number | null>(null);
  const [aviso, setAviso] = useState<string | null>(null);
  const [exportado, setExportado] = useState<string | null>(null);
  const [exportando, setExportando] = useState(false);
  const leitor = useEvento<EstadoLeitor>("voz-leitor", PARADO);
  const parado = leitor.estado === "parado";

  const carregar = useCallback(async () => {
    const r = await commands.filaOuvirListar();
    if (r.status === "ok") setItens(r.data);
    else setAviso(r.error);
  }, []);

  useEffect(() => {
    void carregar();
    void commands.filaOuvirTocando().then(setTocando);
    const parar = listen<number | null>("fila-ouvir", (e) => {
      setTocando(e.payload);
      void carregar();
    });
    return () => {
      void parar.then((f) => f());
    };
  }, [carregar]);

  // A leitura parou: recarrega para mostrar até onde cada item foi ouvido.
  useEffect(() => {
    if (parado) void carregar();
  }, [parado, carregar]);

  const tocar = async (id: number, de: number) => {
    const r = await commands.filaOuvirTocar(id, de);
    setAviso(r.status === "error" ? r.error : null);
  };

  const proximoDe = (id: number) => {
    const i = itens.findIndex((x) => x.id === id);
    return i >= 0 ? itens[i + 1] : undefined;
  };

  const parar = () => {
    void commands.vozParar();
  };

  const pular = () => {
    if (tocando === null) return;
    const prox = proximoDe(tocando);
    if (prox) void tocar(prox.id, 0);
    else parar();
  };

  const mover = async (id: number, para: number) => {
    const r = await commands.filaOuvirMover(id, para);
    if (r.status === "error") setAviso(r.error);
    await carregar();
  };

  const remover = async (id: number) => {
    const r = await commands.filaOuvirRemover(id);
    if (r.status === "error") setAviso(r.error);
    await carregar();
  };

  const exportar = async () => {
    setExportando(true);
    setExportado(null);
    const r = await commands.filaOuvirExportar();
    setExportando(false);
    if (r.status === "ok") setExportado(r.data);
    else setAviso(r.error);
  };

  return (
    <div className="space-y-3">
      <DicaUso id="ouvirDepois" passos={3} />
      <SettingsGroup
        title={t("lalia.voz.fila.titulo")}
        description={t("lalia.voz.fila.descricao")}
      >
        <div className="space-y-3 px-5 py-3">
          {itens.length === 0 && (
            <p className="text-sm text-ink-2">{t("lalia.voz.fila.vazia")}</p>
          )}
          {itens.map((item, i) => {
            const ativo = tocando === item.id && !parado;
            return (
              <div
                key={item.id}
                className="flex flex-wrap items-center gap-2 rounded-lg border border-line p-3"
              >
                <div className="min-w-0 flex-1 space-y-0.5">
                  <p className="truncate text-sm font-medium">
                    {item.titulo || t("lalia.voz.fila.semTitulo")}
                  </p>
                  <p className="text-xs text-ink-2">
                    {ativo
                      ? t("lalia.voz.fila.tocandoAgora", {
                          titulo: item.titulo,
                        })
                      : item.posicao > 0
                        ? t("lalia.voz.fila.ouvidoAte", { n: item.posicao })
                        : null}
                  </p>
                </div>
                {ativo ? (
                  <>
                    <Button size="sm" variant="secondary" onClick={parar}>
                      {t("lalia.voz.fila.parar")}
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={!proximoDe(item.id)}
                      onClick={pular}
                    >
                      {t("lalia.voz.fila.pular")}
                    </Button>
                  </>
                ) : (
                  <Button
                    size="sm"
                    onClick={() => void tocar(item.id, item.posicao)}
                  >
                    {t("lalia.voz.fila.tocar")}
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={i === 0}
                  onClick={() => void mover(item.id, i - 1)}
                >
                  {t("lalia.voz.fila.subir")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={i === itens.length - 1}
                  onClick={() => void mover(item.id, i + 1)}
                >
                  {t("lalia.voz.fila.descer")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => void remover(item.id)}
                >
                  {t("lalia.voz.fila.remover")}
                </Button>
              </div>
            );
          })}
          {itens.length > 0 && (
            <div className="space-y-1">
              <Button
                size="sm"
                variant="secondary"
                disabled={exportando}
                onClick={() => void exportar()}
              >
                {exportando
                  ? t("lalia.voz.fila.exportando")
                  : t("lalia.voz.fila.exportar")}
              </Button>
              <p className="text-xs text-ink-2">
                {t("lalia.voz.fila.exportarDescricao")}
              </p>
              {exportado && (
                <p className="break-all text-xs">
                  {t("lalia.voz.fila.exportado", { caminho: exportado })}
                </p>
              )}
            </div>
          )}
          {aviso && <p className="text-sm text-error">{aviso}</p>}
        </div>
      </SettingsGroup>
    </div>
  );
};
