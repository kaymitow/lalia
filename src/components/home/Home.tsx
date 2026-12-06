// tela Início: atalhos de ação, estado do app, resumo da semana, últimos ditados e uma dica.
import React, { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  BookOpen,
  Check,
  ChevronRight,
  Copy,
  FileText,
  Globe,
  Lightbulb,
  Mic,
  Sparkles,
  Volume2,
} from "lucide-react";
import { commands } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { useSettings } from "@/hooks/useSettings";
import { formatDateTime } from "@/utils/dateFormat";
import { entryText, isDictation } from "@/lib/utils/historyStats";
import { notify } from "@/stores/noticeStore";
import { Keycaps } from "../shared/Keycaps";
import { copyToClipboard } from "../settings/history/clipboard";
import { Button } from "../ui/Button";
import { TextLink } from "../ui/TextLink";
import type { SidebarSection } from "../Sidebar";
import {
  estatisticas,
  estatisticasDosContadores,
  useHomeData,
} from "./homeData";
import { useComandosVoz } from "../comandos/ComandosVozSettings"; //

const ULTIMOS = 3;

const CopyButton: React.FC<{ text: string }> = ({ text }) => {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const id = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(id);
  }, [copied]);

  const copy = async () => {
    if (await copyToClipboard(text)) setCopied(true);
    else notify({ title: t("settings.history.copyError") });
  };
  const Icon = copied ? Check : Copy;

  return (
    <Button
      variant="secondary"
      size="sm"
      onClick={copy}
      className="flex shrink-0 items-center gap-2"
    >
      <Icon size={14} aria-hidden="true" />
      <span aria-live="polite">{t(copied ? "home.copied" : "home.copy")}</span>
    </Button>
  );
};

const Acao: React.FC<{
  icone: React.ReactNode;
  titulo: string;
  descricao: string;
  atalho?: string | null;
  onClick?: () => void;
}> = ({ icone, titulo, descricao, atalho, onClick }) => {
  const osType = useOsType();
  const corpo = (
    <>
      <span className="flex items-center gap-2 text-accent">{icone}</span>
      <span className="font-display text-[17px] leading-tight font-semibold">
        {titulo}
      </span>
      <span className="text-sm text-ink-2">{descricao}</span>
      {atalho && (
        <Keycaps
          binding={atalho}
          osType={osType}
          className="mt-auto pt-2 [&>span]:h-[24px] [&>span]:min-w-[24px] [&>span]:px-[6px] [&>span]:text-[12px]"
        />
      )}
    </>
  );
  const classes =
    "flex min-h-[124px] flex-col items-start gap-1.5 rounded-card border border-line bg-surface p-4 text-left";
  if (!onClick) return <div className={classes}>{corpo}</div>;
  return (
    <button
      type="button"
      onClick={onClick}
      className={`${classes} cursor-pointer transition-colors hover:border-logo-primary focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary`}
    >
      {corpo}
    </button>
  );
};

const Pilula: React.FC<{
  rotulo: string;
  valor: string;
  pronto: boolean | null;
  acao?: { texto: string; onClick: () => void; disabled?: boolean };
}> = ({ rotulo, valor, pronto, acao }) => (
  <div className="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-surface px-4 py-3">
    <div className="min-w-0">
      <p className="text-xs text-ink-3">{rotulo}</p>
      <p
        className={`text-sm font-medium ${pronto === false ? "text-ink-2" : ""}`}
      >
        {valor}
      </p>
    </div>
    {acao && (
      <Button
        variant="secondary"
        size="sm"
        onClick={acao.onClick}
        disabled={acao.disabled}
      >
        {acao.texto}
      </Button>
    )}
  </div>
);

const Semana: React.FC<{ dias: number[]; rotulo: string }> = ({
  dias,
  rotulo,
}) => {
  const max = Math.max(1, ...dias);
  return (
    <div className="flex h-12 items-end gap-1" role="img" aria-label={rotulo}>
      {dias.map((v, i) => (
        <span
          key={i}
          className="w-full rounded-sm bg-logo-primary/70"
          style={{ height: `${Math.max(6, (v / max) * 100)}%` }}
        />
      ))}
    </div>
  );
};

interface HomeProps {
  onShowHistory: () => void;
  onChangeShortcut: () => void;
  onNavigate: (section: SidebarSection) => void;
}

/** A tela inicial: o que fazer, o estado do app, o resumo da semana e a dica do momento. */
export const Home: React.FC<HomeProps> = ({
  onShowHistory,
  onChangeShortcut,
  onNavigate,
}) => {
  const { t, i18n } = useTranslation();
  const { getSetting } = useSettings();
  const osType = useOsType();
  // sem histórico, os últimos ditados não aparecem e o resumo vem dos contadores
  const guardaHistorico = getSetting("ditado")?.guardar_historico ?? true;
  const dados = useHomeData(guardaHistorico);
  const [dica, setDica] = useState(0);
  // as dicas fixas (Esc só com histórico, Dicionário) e uma por comando de voz.
  const comandos = useComandosVoz();
  const minusculaInicial = (s: string) =>
    s.charAt(0).toLocaleLowerCase(i18n.language) + s.slice(1);
  const dicas = [
    ...(guardaHistorico ? [t("lalia.app.home.dicas.esc")] : []),
    t("lalia.app.home.dicas.dicionario"),
    ...comandos.map((c) =>
      t("lalia.app.home.dicaComando", {
        frase: c.frase,
        acao: minusculaInicial(t(`lalia.comandos.desc.${c.id}`)),
      }),
    ),
  ];
  const dicaAtual = dica % dicas.length;
  const [baixando, setBaixando] = useState(false);

  const atalho = (id: string) => getSetting("bindings")?.[id]?.current_binding;
  const shortcut = atalho("transcribe");
  const activation = getSetting("shortcut_activation") ?? "hold_or_toggle";
  const number = new Intl.NumberFormat(i18n.language);
  const { entries, historyFailed, voz, livro, pareada, modeloPronto } = dados;

  const stats = useMemo(
    () =>
      guardaHistorico || !dados.contadores
        ? estatisticas(entries ?? [], Date.now() / 1000)
        : estatisticasDosContadores(dados.contadores),
    [entries, guardaHistorico, dados.contadores],
  );
  const ultimos = useMemo(
    () => (entries ?? []).filter(isDictation).slice(0, ULTIMOS),
    [entries],
  );

  const minutos = (n: number) =>
    n < 1
      ? t("home.underMinute")
      : t("home.minutes", { value: number.format(n) });

  const vozPronta = voz ? voz.motor_ok && voz.modelo_ok : null;
  const baixarVoz = async () => {
    setBaixando(true);
    const r = await commands.vozBaixar();
    if (r.status !== "ok") {
      setBaixando(false);
      notify({ title: r.error });
      return;
    }
    await dados.recarregarVoz();
    setBaixando(false);
  };

  const abrirNotas = async () => {
    const pasta = await commands.ditadoNotasPasta();
    const r = await commands.ditadoAbrirPasta(pasta);
    if (r.status !== "ok") notify({ title: r.error });
  };

  const lerSelecao = () => {
    void commands.vozLerSelecao();
  };

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-6 py-4 sm:px-4">
      <header className="flex flex-col items-start gap-4 pb-1">
        <h1 className="font-display text-[38px] leading-[1.08] font-semibold tracking-[-0.025em] text-balance">
          {t("home.title")}
        </h1>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
          {shortcut && (
            <Keycaps
              binding={shortcut}
              osType={osType}
              className="[&>span]:h-[40px] [&>span]:min-w-[40px] [&>span]:px-[12px] [&>span]:text-[16px]"
            />
          )}
          <p className="max-w-[40ch] text-ink-2">
            {shortcut ? t(`home.hint.${activation}`) : t("home.noShortcut")}{" "}
            <TextLink onClick={onChangeShortcut}>
              {t("home.changeShortcut")}
            </TextLink>
          </p>
        </div>
      </header>

      <section
        aria-label={t("home.stats")}
        className="rounded-card border border-line bg-surface px-6 py-5"
      >
        {historyFailed ? (
          <p role="alert" className="text-error">
            {t("home.loadFailed")}
          </p>
        ) : (
          <div className="grid grid-cols-2 gap-6 max-sm:grid-cols-1">
            <div className="flex flex-col gap-3">
              <h2 className="font-display text-lg font-semibold">
                {t("lalia.app.home.semana")}
              </h2>
              <p className="text-sm text-ink-2">
                {number.format(stats.semana.words)}{" "}
                {t("home.words", { count: stats.semana.words })} ·{" "}
                {minutos(stats.semana.minutesSaved)}
              </p>
              <Semana dias={stats.dias} rotulo={t("lalia.app.home.ritmo")} />
              <p className="text-xs text-ink-3">{t("lalia.app.home.ritmo")}</p>
            </div>
            <div className="flex flex-col gap-3">
              <h2 className="font-display text-lg font-semibold">
                {t("lalia.app.home.total")}
              </h2>
              <p className="font-display text-[30px] leading-none font-semibold lining-nums">
                {number.format(stats.total.words)}
              </p>
              <p className="text-sm text-ink-2">
                {t("home.words", { count: stats.total.words })} ·{" "}
                {minutos(stats.total.minutesSaved)} {t("home.saved")}
              </p>
            </div>
          </div>
        )}
        <p className="mt-4 text-xs text-ink-3">{t("home.estimate")}</p>
      </section>

      <section
        aria-label={t("lalia.app.home.estado")}
        className="flex flex-col gap-3 sm:flex-row"
      >
        <Pilula
          rotulo={t("lalia.app.home.modelo")}
          pronto={modeloPronto}
          valor={
            modeloPronto === null
              ? "…"
              : modeloPronto
                ? t("lalia.app.home.pronto")
                : t("lalia.app.home.modeloFalta")
          }
          acao={
            modeloPronto === false
              ? {
                  texto: t("lalia.app.home.escolherModelo"),
                  onClick: () => onNavigate("general"),
                }
              : undefined
          }
        />
        <Pilula
          rotulo={t("lalia.app.home.voz")}
          pronto={vozPronta}
          valor={
            vozPronta === null
              ? "…"
              : vozPronta
                ? t("lalia.app.home.pronto")
                : t("lalia.app.home.vozFalta")
          }
          acao={
            vozPronta === false
              ? {
                  texto: baixando
                    ? t("lalia.app.home.baixando")
                    : t("lalia.app.home.baixarVoz"),
                  onClick: () => void baixarVoz(),
                  disabled: baixando || voz?.baixando === true,
                }
              : undefined
          }
        />
        <Pilula
          rotulo={t("lalia.app.home.extensao")}
          pronto={pareada}
          valor={
            pareada
              ? t("lalia.app.home.pareada")
              : t("lalia.app.home.naoPareada")
          }
          acao={
            pareada
              ? undefined
              : {
                  texto: t("lalia.app.home.parear"),
                  onClick: () => onNavigate("leitor"),
                }
          }
        />
      </section>

      <section aria-label={t("lalia.app.home.acoes")}>
        <div className="grid grid-cols-2 gap-3 md:grid-cols-3">
          <Acao
            icone={<Mic size={18} aria-hidden="true" />}
            titulo={t("lalia.app.home.ditar")}
            descricao={t("lalia.app.home.ditarDesc")}
            atalho={shortcut}
          />
          <Acao
            icone={<Volume2 size={18} aria-hidden="true" />}
            titulo={t("lalia.app.home.ler")}
            descricao={t("lalia.app.home.lerDesc")}
            atalho={atalho("ler_selecao")}
            onClick={lerSelecao}
          />
          <Acao
            icone={<FileText size={18} aria-hidden="true" />}
            titulo={t("lalia.app.home.nota")}
            descricao={t("lalia.app.home.notaDesc")}
            onClick={() => void abrirNotas()}
          />
          <Acao
            icone={<Sparkles size={18} aria-hidden="true" />}
            titulo={t("lalia.app.home.prompt")}
            descricao={t("lalia.app.home.promptDesc")}
            atalho={atalho("lalia_prompt")}
            onClick={() => onNavigate("limpeza")}
          />
          <Acao
            icone={<BookOpen size={18} aria-hidden="true" />}
            titulo={t("lalia.app.home.livro")}
            descricao={
              livro
                ? t("lalia.app.home.livroAndamento", {
                    titulo: livro.titulo,
                    percent: Math.round(
                      (livro.gerados / livro.capitulos) * 100,
                    ),
                  })
                : t("lalia.app.home.livroNovo")
            }
            onClick={() => onNavigate("leitor")}
          />
          <Acao
            icone={<Globe size={18} aria-hidden="true" />}
            titulo={t("lalia.app.home.extensaoAcao")}
            descricao={
              pareada
                ? t("lalia.app.home.pareadaCurta")
                : t("lalia.app.home.naoPareadaCurta")
            }
            onClick={() => onNavigate("leitor")}
          />
        </div>
      </section>

      {guardaHistorico && (
        <section
          aria-labelledby="ultimos-ditados"
          className="rounded-card border border-line bg-surface px-6 py-5"
        >
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2
              id="ultimos-ditados"
              className="font-display text-lg font-semibold"
            >
              {t("lalia.app.home.ultimos")}
            </h2>
            <TextLink onClick={onShowHistory}>{t("home.seeAll")}</TextLink>
          </div>
          {historyFailed ? null : ultimos.length > 0 ? (
            <ul className="mt-4 flex flex-col divide-y divide-line">
              {ultimos.map((e) => (
                <li
                  key={e.id}
                  className="flex flex-wrap items-start justify-between gap-3 py-3 first:pt-0 last:pb-0"
                >
                  <div className="min-w-0 flex-1">
                    <time
                      className="text-xs text-ink-3"
                      dateTime={new Date(e.timestamp * 1000).toISOString()}
                    >
                      {formatDateTime(String(e.timestamp), i18n.language)}
                    </time>
                    <p className="mt-1 line-clamp-2 font-display text-[17px] leading-[1.45] break-words whitespace-pre-wrap select-text cursor-text">
                      {entryText(e)}
                    </p>
                  </div>
                  <CopyButton text={entryText(e)} />
                </li>
              ))}
            </ul>
          ) : (
            entries && <p className="mt-3 text-ink-2">{t("home.empty")}</p>
          )}
        </section>
      )}

      <section
        aria-labelledby="dica"
        className="flex items-start gap-4 rounded-card border border-line bg-surface px-6 py-5"
      >
        <Lightbulb
          size={20}
          aria-hidden="true"
          className="mt-1 shrink-0 text-accent"
        />
        <div className="min-w-0 flex-1">
          <h2
            id="dica"
            className="text-xs font-medium tracking-wide text-ink-3 uppercase"
          >
            {t("lalia.app.home.dica")}
          </h2>
          <p className="mt-1 font-display text-[17px] leading-[1.5]">
            {dicas[dicaAtual]}
          </p>
        </div>
        <button
          type="button"
          onClick={() => setDica((d) => (d + 1) % dicas.length)}
          aria-label={t("lalia.app.home.proximaDica")}
          className="shrink-0 cursor-pointer rounded-lg p-2 text-ink-2 hover:bg-wash focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
        >
          <ChevronRight size={18} aria-hidden="true" />
        </button>
      </section>
    </div>
  );
};
