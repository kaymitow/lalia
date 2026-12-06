// zona de perigo de Avançado: desinstalar a Lalia e apagar o que ela criou.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type Categoria,
  type Escolhas,
  type Plano,
} from "@/bindings";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { notify } from "@/stores/noticeStore";

const formatar = (bytes: number, idioma: string) => {
  if (bytes <= 0) return "—";
  const unidades = ["B", "KB", "MB", "GB"];
  let valor = bytes;
  let i = 0;
  while (valor >= 1024 && i < unidades.length - 1) {
    valor /= 1024;
    i++;
  }
  const casas = i >= 2 ? 1 : 0;
  return `${valor.toLocaleString(idioma, { maximumFractionDigits: casas, minimumFractionDigits: casas })} ${unidades[i]}`;
};

// Cada caixa soma as categorias do Rust (ver `Escolhas::inclui` em desinstalar.rs).
type Grupo =
  | "programa"
  | "modelos"
  | "configuracoes"
  | "historico"
  | "arquivos";
const GRUPOS: { id: Grupo; categorias: Categoria[] }[] = [
  { id: "programa", categorias: ["caches", "logs", "inicializacao"] },
  { id: "modelos", categorias: ["modelos", "voz"] },
  {
    id: "configuracoes",
    categorias: ["configuracoes", "token", "receitas", "credenciais"],
  },
  { id: "historico", categorias: ["historico"] },
  { id: "arquivos", categorias: ["livros", "notas"] },
];

interface Resultado {
  desinstalador: boolean;
  portatil: boolean;
  pasta_exe: string;
  agendados: string[];
  falhas: string[];
}

export const Desinstalar: React.FC = () => {
  const { t, i18n } = useTranslation();
  const [aberto, setAberto] = useState(false);
  // Os meus arquivos (livros, notas) ficam por padrão: são do usuário, não da Lalia.
  const [escolhas, setEscolhas] = useState<Escolhas>({
    modelos: true,
    configuracoes: true,
    historico: true,
    arquivos: false,
  });
  const [plano, setPlano] = useState<Plano | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [resultado, setResultado] = useState<Resultado | null>(null);

  useEffect(() => {
    if (!aberto) return;
    let cancelado = false;
    commands.desinstalarPlano().then((r) => {
      if (cancelado) return;
      if (r.status === "ok") setPlano(r.data);
      else
        notify({ title: t("lalia.app.desinstalar.erro", { erro: r.error }) });
    });
    return () => {
      cancelado = true;
    };
  }, [aberto, t]);

  const fechar = (valor: boolean) => {
    if (ocupado) return;
    setAberto(valor);
    if (!valor) setResultado(null);
  };

  const executar = async () => {
    setOcupado(true);
    const r = await commands.desinstalarExecutar(escolhas);
    setOcupado(false);
    if (r.status !== "ok") {
      notify({ title: t("lalia.app.desinstalar.erro", { erro: r.error }) });
      return;
    }
    if (r.data.desinstalador) {
      // O desinstalador do Windows espera o app fechar: sai agora.
      await commands.desinstalarSair();
      return;
    }
    setResultado(r.data);
  };

  const itens = plano?.itens ?? [];

  return (
    <>
      <div className="max-w-3xl w-full mx-auto">
        <section
          aria-labelledby="desinstalar-titulo"
          className="rounded-lg border border-error/40 bg-surface px-6 py-5"
        >
          <h2
            id="desinstalar-titulo"
            className="font-display text-lg font-semibold tracking-[-0.01em] text-error"
          >
            {t("lalia.app.desinstalar.titulo")}
          </h2>
          <p className="mt-1 text-sm text-ink-2">
            {t("lalia.app.desinstalar.aviso")}
          </p>
          <div className="mt-4">
            <Button variant="danger" onClick={() => setAberto(true)}>
              {t("lalia.app.desinstalar.botao")}
            </Button>
          </div>
        </section>
      </div>

      <Dialog
        open={aberto}
        onOpenChange={fechar}
        title={t("lalia.app.desinstalar.dialogo.titulo")}
        description={t("lalia.app.desinstalar.dialogo.intro")}
        closeLabel={t("lalia.app.desinstalar.dialogo.cancelar")}
        dismissible={!ocupado}
        closeOnBackdrop={!ocupado}
        footer={
          resultado ? (
            <Button
              variant="primary"
              onClick={() => void commands.desinstalarSair()}
            >
              {t("lalia.app.desinstalar.resultado.fechar")}
            </Button>
          ) : (
            <>
              <Button
                variant="secondary"
                onClick={() => fechar(false)}
                disabled={ocupado}
              >
                {t("lalia.app.desinstalar.dialogo.cancelar")}
              </Button>
              <Button
                variant="danger"
                onClick={() => void executar()}
                disabled={ocupado || !plano}
              >
                {ocupado
                  ? t("lalia.app.desinstalar.dialogo.apagando")
                  : t("lalia.app.desinstalar.dialogo.confirmar")}
              </Button>
            </>
          )
        }
      >
        {resultado ? (
          <div className="flex flex-col gap-3 text-sm">
            {resultado.portatil ? (
              <p>
                {t("lalia.app.desinstalar.resultado.portatil", {
                  pasta: resultado.pasta_exe,
                })}
              </p>
            ) : null}
            {resultado.agendados.length > 0 && (
              <p>{t("lalia.app.desinstalar.resultado.agendados")}</p>
            )}
            {resultado.falhas.length > 0 && (
              <p role="alert" className="text-error">
                {t("lalia.app.desinstalar.resultado.falhas", {
                  lista: resultado.falhas.join("; "),
                })}
              </p>
            )}
          </div>
        ) : (
          <div className="flex flex-col gap-4">
            <ul className="divide-y divide-line rounded-lg border border-line">
              {GRUPOS.map(({ id, categorias }) => {
                const doGrupo = itens.filter((i) =>
                  categorias.includes(i.categoria),
                );
                const bytes = doGrupo.reduce((n, i) => n + i.bytes, 0);
                const fixo = id === "programa";
                const marcado = fixo || escolhas[id];
                return (
                  <li key={id}>
                    <label
                      className={`flex items-start gap-3 px-4 py-2.5 text-sm ${fixo ? "" : "cursor-pointer"}`}
                      title={doGrupo.flatMap((i) => i.caminhos).join(", ")}
                    >
                      <input
                        type="checkbox"
                        className="mt-1"
                        checked={marcado}
                        disabled={ocupado || fixo}
                        onChange={(e) =>
                          !fixo &&
                          setEscolhas({ ...escolhas, [id]: e.target.checked })
                        }
                      />
                      <span className="min-w-0 flex-1">
                        <span className="block font-medium">
                          {t(`lalia.app.desinstalar.grupos.${id}`)}
                        </span>
                        <span className="block text-ink-3">
                          {t(`lalia.app.desinstalar.grupos.${id}Desc`)}
                        </span>
                        {id === "arquivos" && marcado && (
                          <span role="alert" className="mt-1 block text-error">
                            {t("lalia.app.desinstalar.grupos.arquivosAviso")}
                          </span>
                        )}
                      </span>
                      <span className="shrink-0 text-ink-3 tabular-nums">
                        {bytes > 0 ? formatar(bytes, i18n.language) : ""}
                      </span>
                    </label>
                  </li>
                );
              })}
            </ul>

            {plano && plano.deixados.length > 0 && (
              <div className="text-sm text-ink-2">
                <p>{t("lalia.app.desinstalar.dialogo.deixados")}</p>
                <ul className="mt-1 list-disc pl-5 break-all">
                  {plano.deixados.map((p) => (
                    <li key={p}>{p}</li>
                  ))}
                </ul>
              </div>
            )}

            {plano && (
              <p className="text-sm text-ink-2">
                {plano.instalada
                  ? t("lalia.app.desinstalar.dialogo.instalada")
                  : plano.portatil
                    ? t("lalia.app.desinstalar.dialogo.portatil")
                    : null}
              </p>
            )}
          </div>
        )}
      </Dialog>
    </>
  );
};
