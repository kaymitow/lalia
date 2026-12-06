import { emit, listen } from "@tauri-apps/api/event";
import {
  BookOpen,
  MessageCircle,
  Mic,
  Sparkles,
  type LucideIcon,
} from "lucide-react";
import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import "./RecordingOverlay.css";
import { commands, events } from "@/bindings";
import type {
  EstadoLeitor,
  Notice,
  StreamPhase,
  StreamPhaseEvent,
  StreamTextEvent,
  StreamWorkKind,
} from "@/bindings";
import { AnimacaoCanvas } from "@/components/overlay/AnimacaoCanvas";
import {
  ANIMACAO_PADRAO,
  type AnimacaoId,
  eAnimacao,
  NIVEIS,
} from "@/components/overlay/animacoes";
import { NoticeBadgeIcon } from "@/components/icons/NoticeBadgeIcon";
import i18n, { syncLanguageFromSettings } from "@/i18n";
import { noticeDisplay } from "@/lib/notices";
import type { ModelStateEvent } from "@/lib/types/events";
import { getLanguageDirection } from "@/lib/utils/rtl";
import { aplicarAparencia } from "@/lib/utils/aparencia";

type OverlayState =
  | "recording"
  | "streaming"
  | "transcribing"
  | "processing"
  | "notice"
  | "live_notice"
  | "player" // mini-player de leitura dentro da pílula
  | "pendente"; // ouvir antes de colar, com Colar e Descartar

// modos do painel único (Ctrl + Espaço), na ordem das setas e do botão de modo:
// Ditado (que também salva nota), Prompt, Ler (que também revisa) e Lia ("conversa" por dentro).
// "conversa" só chega do backend quando a Lia está ligada (ver `ordem_modos`).
type PainelModo = "ditado" | "prompt" | "ler" | "conversa";
const MODOS: PainelModo[] = ["ditado", "prompt", "ler", "conversa"];
// Ícone de cada modo no menu da pílula.
const ICONE_MODO: Record<PainelModo, LucideIcon> = {
  ditado: Mic,
  prompt: Sparkles,
  ler: BookOpen,
  conversa: MessageCircle,
};
const VELOCIDADES = [1, 1.25, 1.5, 0.75];

const isNoticeState = (state: OverlayState) =>
  state === "notice" || state === "live_notice";

// Matches the delay in `hide_recording_overlay`, so a notice can fade out.
const OVERLAY_FADE_MS = 300;

// Only call out a model load in the Live preview once it has run this long.
// Warm loads finish in well under this (~0.2s on Apple Silicon, ~1.5s on a
// Windows CPU backend), so the common case never flashes a loading notice while
// the user is speaking; cold loads can take 40s+.
const SLOW_MODEL_LOAD_MS = 2000;

// 13px padding on each side, the 16px badge and its 7px gap.
const NOTICE_PILL_CHROME = 49;

const RecordingOverlay: React.FC = () => {
  const { t } = useTranslation();
  const [isVisible, setIsVisible] = useState(false);
  const [state, setState] = useState<OverlayState>("recording");
  // `Stream::play()` returning does not mean hardware callbacks are flowing.
  // Stay visually in an arming state until the backend processes the first
  // actual microphone sample chunk.
  const [captureReady, setCaptureReady] = useState(false);
  // Recording starts while the model loads in the background. Say so, otherwise
  // a cold start looks like an empty Live preview that ignores speech, then a
  // hung "Transcribing..." spinner. Once recording stops, any in-flight load is
  // the wait, so the working label reflects it immediately; the Live notice
  // waits for the load to be slow so fast loads don't flash it mid-speech.
  const [modelLoading, setModelLoading] = useState(false);
  const [modelLoadSlow, setModelLoadSlow] = useState(false);
  const modelLoadTimerRef = useRef<ReturnType<typeof setTimeout>>();
  // Latched per Live session: once the loading notice has opened the panel, keep
  // it open after the load so it doesn't collapse and reopen when text arrives.
  const [loadNoticeShown, setLoadNoticeShown] = useState(false);
  // os níveis do microfone vão para um ref; o canvas os lê a cada quadro,
  // então cada nível novo não re-renderiza o overlay.
  const niveisRef = useRef<number[]>(Array(NIVEIS).fill(0));
  const [animacao, setAnimacao] = useState<AnimacaoId>(ANIMACAO_PADRAO);
  const [streamText, setStreamText] = useState<StreamTextEvent>({
    committed: "",
    tentative: "",
  });
  const [phase, setPhase] = useState<StreamPhase>("listening");
  const [workKind, setWorkKind] = useState<StreamWorkKind>("transcribing");
  const [elapsed, setElapsed] = useState(0);
  // Bumped on each new streaming session so the Live card remounts fresh (replays
  // the pop-in, and never animates in from the previous panel's open size).
  const [session, setSession] = useState(0);
  // Overlay placement (top vs bottom of the screen). The Live panel grows downward
  // from a top overlay (oldest line under the pill) and upward from a bottom one.
  const [position, setPosition] = useState<"top" | "bottom">("bottom");
  // True once live text overflows the cap. A top overlay fades its top edge only
  // while overflowing, so the resting first line stays crisp flush under the pill.
  const [overflowing, setOverflowing] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [noticeWidth, setNoticeWidth] = useState<number>();
  const noticeProbeRef = useRef<HTMLSpanElement>(null);
  const fadeTimerRef = useRef<ReturnType<typeof setTimeout>>();

  // painel único — modo atual, se a gravação é do Ctrl + Espaço (só aí o modo
  // troca), estado da IA, seleção lida ao abrir e leitor.
  const [modo, setModo] = useState<PainelModo>("ditado");
  const [painelAtivo, setPainelAtivo] = useState(false);
  // Modos visíveis (o backend só manda os ligados) e se o menu está aberto.
  const [modosVisiveis, setModosVisiveis] = useState<PainelModo[]>(MODOS);
  const [menuAberto, setMenuAberto] = useState(false);
  const [iaEstado, setIaEstado] = useState("desligada");
  const [selecao, setSelecao] = useState("");
  const [leitor, setLeitor] = useState<EstadoLeitor | null>(null);
  const [velocidade, setVelocidade] = useState(1);
  // Live-text scroll-back: the text region "sticks" to the newest line while the
  // user is at the bottom; if they scroll up to read history, auto-follow pauses
  // until they scroll back down.
  const capRef = useRef<HTMLDivElement>(null);
  const pinnedRef = useRef(true);
  const direction = getLanguageDirection(i18n.language);

  useEffect(() => {
    const setupEventListeners = async () => {
      const unlistenNotice = await listen<Notice>("overlay-notice", (event) => {
        clearTimeout(fadeTimerRef.current);
        setNotice(event.payload);
      });

      const unlistenShow = await listen("show-overlay", async (event) => {
        const overlayState = event.payload as OverlayState;
        clearTimeout(fadeTimerRef.current);
        if (!isNoticeState(overlayState)) setNotice(null);
        // Reset synchronously before settings I/O. A fast microphone can emit
        // recording-ready while the awaits below are in flight; resetting after
        // them would overwrite that event and leave the overlay stuck arming.
        if (overlayState === "recording" || overlayState === "streaming") {
          setCaptureReady(false);
          niveisRef.current = Array(NIVEIS).fill(0);
          setStreamText({ committed: "", tentative: "" });
        }

        await syncLanguageFromSettings();
        // The Live panel flows downward from a top overlay and upward from a
        // bottom one; read the placement so the layout can flip to match.
        try {
          const settings = await commands.getAppSettings();
          if (settings.status === "ok") {
            setPosition(
              settings.data.overlay_position === "top" ? "top" : "bottom",
            );
            // a Aparência (cor, contraste e animação) antes de a pílula aparecer.
            aplicarAparencia(settings.data.aparencia);
            const escolhida = settings.data.aparencia?.animacao_pilula ?? "";
            setAnimacao(eAnimacao(escolhida) ? escolhida : ANIMACAO_PADRAO);
          }
          setIaEstado(await commands.ditadoIaEstado());
        } catch {
          // Keep the previous/default placement if settings can't be read.
        }
        setState(overlayState);
        if (overlayState === "streaming") {
          setPhase("listening");
          setWorkKind("transcribing");
          setElapsed(0);
          setLoadNoticeShown(false);
          setSession((s) => s + 1); // remount the card fresh for this session
        }
        setIsVisible(true);
      });

      const unlistenHide = await listen("hide-overlay", () => {
        setMenuAberto(false);
        setIsVisible(false);
        setCaptureReady(false);
        // A notice keeps rendering while it fades. Dropping the transcript here
        // stops a later notice from showing an old session's text.
        clearTimeout(fadeTimerRef.current);
        fadeTimerRef.current = setTimeout(() => {
          setNotice(null);
          setStreamText({ committed: "", tentative: "" });
        }, OVERLAY_FADE_MS);
      });

      const unlistenReady = await listen("recording-ready", () => {
        setElapsed(0);
        setCaptureReady(true);
      });

      // Only stores the levels. The canvas smooths and draws them every frame.
      const unlistenLevel = await listen<number[]>("mic-level", (event) => {
        niveisRef.current = event.payload as number[];
      });

      // o backend diz o modo atual (início da gravação ou troca por voz).
      const unlistenModo = await listen<string>("painel-modo", (event) => {
        const m = event.payload;
        if (MODOS.includes(m as PainelModo)) setModo(m as PainelModo);
      });
      const unlistenModos = await listen<string[]>("painel-modos", (event) => {
        setModosVisiveis(
          event.payload.filter((m): m is PainelModo =>
            MODOS.includes(m as PainelModo),
          ),
        );
      });
      const unlistenPainel = await listen<boolean>("painel-ativo", (event) => {
        setPainelAtivo(event.payload === true);
      });

      // a seleção copiada ao abrir o painel ("" quando não há).
      const unlistenSelecao = await listen<string>(
        "painel-selecao",
        (event) => {
          setSelecao(event.payload ?? "");
        },
      );

      // estado do leitor. Mostra o mini-player enquanto lê.
      const unlistenLeitor = await listen<EstadoLeitor>(
        "voz-leitor",
        (event) => {
          setLeitor(event.payload);
        },
      );

      const unlistenStream = await events.streamTextEvent.listen((event) => {
        setStreamText(event.payload);
      });

      const unlistenPhase = await events.streamPhaseEvent.listen((event) => {
        const payload: StreamPhaseEvent = event.payload;
        setPhase(payload.phase);
        if (payload.kind) setWorkKind(payload.kind);
      });

      // The backend ends every `loading_started` with exactly one of completed
      // or failed, so only those end a load. Other events (e.g. `unloaded` from
      // the idle watcher) aren't ordered against an in-flight load and must not
      // clear it.
      const unlistenModel = await listen<ModelStateEvent>(
        "model-state-changed",
        (event) => {
          const type = event.payload.event_type;
          if (type === "loading_started") {
            clearTimeout(modelLoadTimerRef.current);
            setModelLoading(true);
            setModelLoadSlow(false);
            modelLoadTimerRef.current = setTimeout(
              () => setModelLoadSlow(true),
              SLOW_MODEL_LOAD_MS,
            );
          } else if (
            type === "loading_completed" ||
            type === "loading_failed"
          ) {
            clearTimeout(modelLoadTimerRef.current);
            setModelLoading(false);
            setModelLoadSlow(false);
          }
        },
      );

      return () => {
        unlistenNotice();
        unlistenShow();
        unlistenHide();
        unlistenReady();
        unlistenLevel();
        unlistenModo();
        unlistenModos();
        unlistenPainel();
        unlistenSelecao();
        unlistenLeitor();
        unlistenStream();
        unlistenPhase();
        unlistenModel();
        clearTimeout(modelLoadTimerRef.current);
        clearTimeout(fadeTimerRef.current);
      };
    };

    setupEventListeners();
  }, []);

  // Elapsed capture timer starts only once microphone samples are flowing.
  useEffect(() => {
    if (state !== "streaming" || !isVisible || !captureReady) return;
    const id = setInterval(() => setElapsed((e) => e + 1), 1000);
    return () => clearInterval(id);
  }, [state, isVisible, captureReady]);

  // Stick to the bottom as text streams in — but only while pinned, so a user who
  // has scrolled up to read history isn't yanked back down by the next chunk.
  useLayoutEffect(() => {
    const el = capRef.current;
    if (!el) return;
    // Fade the top edge only once text actually overflows the cap.
    setOverflowing(el.scrollHeight > el.clientHeight + 1);
    if (pinnedRef.current) el.scrollTop = el.scrollHeight;
  }, [streamText]);

  // `session` re-runs this when a new Live session starts mid-load (e.g. a
  // retry during a cold load), since the reset doesn't change the other deps.
  useEffect(() => {
    if (modelLoadSlow && state === "streaming") setLoadNoticeShown(true);
  }, [modelLoadSlow, state, session]);

  // Each fresh streaming session starts pinned to the bottom, fade cleared.
  useEffect(() => {
    pinnedRef.current = true;
    setOverflowing(false);
  }, [session]);

  const shownNotice = notice && isNoticeState(state) ? notice : null;
  const noticeTitle = shownNotice
    ? t(noticeDisplay(shownNotice.code).title)
    : "";

  // CSS can't animate to an intrinsic width, so a notice pill gets a measured one.
  useLayoutEffect(() => {
    const probe = noticeProbeRef.current;
    if (!probe) return;
    setNoticeWidth(
      Math.ceil(probe.getBoundingClientRect().width) + NOTICE_PILL_CHROME,
    );
  }, [noticeTitle, isVisible]);

  // Hooks ficam antes do retorno antecipado abaixo (senão o React quebra ao aparecer).
  // A janela cresce para caber o menu; fecha sozinho quando o painel deixa de valer.
  useEffect(() => {
    void emit("painel-menu", menuAberto && painelAtivo);
  }, [menuAberto, painelAtivo]);
  useEffect(() => {
    if (!painelAtivo) setMenuAberto(false);
  }, [painelAtivo]);

  if (!isVisible && !shownNotice) return null;

  // Re-pin when the user is within ~a line of the bottom; unpin otherwise.
  const handleStreamScroll = () => {
    const el = capRef.current;
    if (!el) return;
    pinnedRef.current = el.scrollHeight - el.scrollTop - el.clientHeight <= 16;
  };

  const fmtTime = (s: number) =>
    `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

  const transcribingLabel = modelLoading
    ? t("overlay.loadingModel")
    : t("overlay.transcribing");

  // "Ler isto": o app descarta a gravação (sem colar nem guardar) e lê a seleção do painel.
  const lerIsto = () => {
    commands.painelLerSelecao();
  };

  const cicloVelocidade = async () => {
    try {
      const cfg = await commands.vozObterConfig();
      const atual = VELOCIDADES.indexOf(cfg.velocidade);
      const proxima = VELOCIDADES[(atual + 1) % VELOCIDADES.length];
      await commands.vozSalvarConfig({ ...cfg, velocidade: proxima });
      setVelocidade(proxima);
    } catch {
      // Sem a configuração, a velocidade fica como estava.
    }
  };

  // ---- Shared building blocks (one visual language for every overlay form) ----
  // ponto da IA ao lado do ponto de gravação: pronta, carregando, falhou ou
  // configurada e ainda sem uso. Some com a IA desligada.
  const iaPonto =
    iaEstado !== "desligada" ? (
      <span
        className={`sia ${iaEstado}`}
        role="img"
        aria-label={t(`lalia.ditado.ia.estado.${iaEstado}`)}
        title={t(`lalia.ditado.ia.estado.${iaEstado}`)}
      />
    ) : null;

  // só no Ctrl + Espaço, o chevron depois do rótulo abre o menu de modos (clicar no
  // nome faz o mesmo). Um clique escolhe direto; as setas do teclado continuam trocando de um em um.
  const alternarMenu = () => setMenuAberto((v) => !v);
  const modoBtn = painelAtivo ? (
    <button
      className="sx smodo-seta"
      aria-label={t("lalia.ditado.painel.escolherModo")}
      aria-haspopup="menu"
      aria-expanded={menuAberto}
      title={t("lalia.ditado.painel.escolherModo")}
      onClick={alternarMenu}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path
          d={menuAberto ? "M4 10 L8 6 L12 10" : "M4 6 L8 10 L12 6"}
          stroke="currentColor"
          strokeWidth="1.6"
          fill="none"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    </button>
  ) : null;

  const menuModos =
    painelAtivo && menuAberto ? (
      <div
        className={`smodo-menu ${position}`}
        role="menu"
        onClick={(e) => e.stopPropagation()}
      >
        {modosVisiveis.map((m) => {
          const Icone = ICONE_MODO[m];
          return (
            <button
              key={m}
              role="menuitemradio"
              aria-checked={m === modo}
              className={`smodo-item ${m === modo ? "atual" : ""}`}
              onClick={() => {
                emit("painel-definir-modo", m);
                setMenuAberto(false);
              }}
            >
              <Icone size={14} aria-hidden="true" />
              <span>{t(`lalia.ditado.painel.modos.${m}`)}</span>
            </button>
          );
        })}
      </div>
    ) : null;

  // Center slot of the listening row: the "Ler isto" action or the animation (the
  // default), then the mode chevron. The animation is a canvas outside React's render
  // loop; its color is the CSS color of `.swave canvas` (accent, muted while arming).
  const centro =
    modo === "ler" ? (
      <div className="swave">
        {selecao ? (
          <button className="sleristo" onClick={lerIsto}>
            {t("lalia.ditado.painel.lerIsto")}
          </button>
        ) : (
          <span className="swork-label" role="status">
            {t("lalia.ditado.painel.nadaSelecionado")}
          </span>
        )}
        {modoBtn}
      </div>
    ) : (
      <div className={`swave ${captureReady ? "ready" : "arming"}`}>
        <AnimacaoCanvas
          animacao={animacao}
          niveis={niveisRef}
          ativo={captureReady && isVisible}
          cor="currentColor"
          largura={54}
          altura={24}
        />
        <span
          className={`sstate ${painelAtivo ? "clicavel" : ""}`}
          role="status"
          onClick={painelAtivo ? alternarMenu : undefined}
        >
          {modo !== "ditado"
            ? t(`lalia.ditado.painel.modos.${modo}`)
            : t(captureReady ? "overlay.listening" : "overlay.starting")}
        </span>
        {modoBtn}
      </div>
    );

  const cancelBtn = (
    <button
      className="sx"
      aria-label={t("overlay.cancel")}
      onClick={() => commands.cancelOperation()}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path
          d="M4 4 L12 12 M12 4 L4 12"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
        />
      </svg>
    </button>
  );

  // dot (left) | waveform (center) | timer + cancel (right) — same structure for
  // pill & panel, so the Live morph is a pure width change.
  const listeningRow = (showTimer: boolean, showCancel: boolean) => (
    <div className="sbase">
      <div className="sbase-l">
        <span className={`sdot ${captureReady ? "ready" : "arming"}`} />
        {iaPonto}
      </div>
      {centro}
      <div className="sbase-r">
        {showTimer && <span className="stimer">{fmtTime(elapsed)}</span>}
        {showCancel && cancelBtn}
      </div>
    </div>
  );

  // spinner (left) | label (center) | cancel (right) — same 3-zone grid as the
  // listening row, so the label is centered.
  const workingRow = (label: string, showCancel: boolean) => (
    <div className="sbase">
      <div className="sbase-l">
        <span className="sspinner" />
      </div>
      <span className="swork-label" role="status">
        {label}
      </span>
      <div className="sbase-r">{showCancel && cancelBtn}</div>
    </div>
  );

  const noticeRow = (
    <div className="sbase snotice">
      <NoticeBadgeIcon className="nglyph" />
      <span className="nlabel" role="alert">
        {noticeTitle}
      </span>
    </div>
  );
  const noticeProbe = shownNotice && (
    <span ref={noticeProbeRef} className="nlabel nprobe" aria-hidden="true">
      {noticeTitle}
    </span>
  );
  const noticeClass = shownNotice ? `cnotice level-${shownNotice.level}` : "";
  const dismissNotice = shownNotice
    ? () => commands.dismissOverlayNotice()
    : undefined;

  // ---- Live overlay: a pill that sculpts open into a panel ----
  const liveNotice = state === "live_notice" ? shownNotice : null;
  if (state === "streaming" || liveNotice) {
    const hasText =
      streamText.committed.length > 0 || streamText.tentative.length > 0;
    const working = !liveNotice && phase === "working";
    // A notice keeps the transcript; with none, the panel explains the notice.
    const noticeText =
      liveNotice && !hasText
        ? (noticeDisplay(liveNotice.code).explanation?.(t) ?? liveNotice.detail)
        : null;
    // While listening, a slow model load opens the panel with a notice where the
    // text would be, so speech that isn't transcribing yet doesn't look ignored.
    const loadingNotice = !liveNotice && modelLoadSlow && !working && !hasText;
    // Keep the panel open whenever there's text — even while finalizing — so the
    // transcript stays put under a working spinner instead of collapsing and
    // squishing the text mid-stream. Only fall back to the small working pill
    // when there was no text to preserve.
    const open = liveNotice
      ? hasText || !!noticeText
      : hasText || loadingNotice || (loadNoticeShown && !working);
    const collapsed = working && !hasText;

    return (
      <div dir={direction} className={`ov-stage ${position}`}>
        {noticeProbe}
        {menuModos}
        <div
          key={session}
          className={`scard ${open ? "open" : ""} ${collapsed ? "working" : ""} ${
            isVisible ? "" : "leaving"
          } ${noticeClass}`}
          style={liveNotice && !open ? { width: noticeWidth } : undefined}
          onClick={dismissNotice}
        >
          <div className="stext">
            <div className="stext-clip">
              <div
                className={`stext-cap ${overflowing ? "overflowing" : ""}`}
                ref={capRef}
                onScroll={handleStreamScroll}
              >
                <p>
                  {loadingNotice && (
                    <span className="sloading">
                      {t("overlay.loadingModel")}
                    </span>
                  )}
                  {noticeText && <span className="ndetail">{noticeText}</span>}
                  <span className="committed">
                    {streamText.committed ? streamText.committed + " " : ""}
                  </span>
                  <span className="tentative">{streamText.tentative}</span>
                  {/* Drop the blinking caret once finalizing — it's no longer
                      capturing, and a static spinner conveys the work. */}
                  {!working && !loadingNotice && !liveNotice && (
                    <span className="scaret" />
                  )}
                </p>
              </div>
            </div>
          </div>
          {liveNotice
            ? noticeRow
            : working
              ? workingRow(
                  workKind === "polishing"
                    ? t("overlay.processing")
                    : transcribingLabel,
                  true,
                )
              : listeningRow(open, true)}
        </div>
      </div>
    );
  }

  // ouvir antes de colar: o texto foi lido e espera "Colar" ou "Descartar".
  if (state === "pendente") {
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        <div className="scard compact">
          <div className="sbase">
            <span className="swork-label" role="status">
              {t("lalia.ditado.pendente.titulo")}
            </span>
            <div className="sbase-r">
              <button
                className="smodo-seta"
                onClick={() => void commands.ditadoColarPendente()}
              >
                {t("lalia.ditado.pendente.colar")}
              </button>
              <button
                className="smodo-seta"
                onClick={() => void commands.ditadoDescartarPendente()}
              >
                {t("lalia.ditado.pendente.descartar")}
              </button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  // mini-player. Enquanto o leitor fala, a pílula mostra pausar, velocidade e parar.
  if (state === "player") {
    const pausado = leitor?.estado === "pausado";
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        <div className="scard compact splayer-card">
          <div className="sbase splayer">
            <div className="sbase-l">
              <span className="sdot ready" />
            </div>
            <span className="swork-label plabel" role="status">
              {leitor && leitor.total > 0 ? (
                <>
                  <span className="plabel-long">
                    {t("lalia.ditado.painel.lendo", {
                      atual: leitor.atual,
                      total: leitor.total,
                    })}
                  </span>
                  <span className="plabel-short">{`${leitor.atual}/${leitor.total}`}</span>
                </>
              ) : (
                t("lalia.ditado.painel.sintetizando")
              )}
            </span>
            <div className="sbase-r">
              <button
                className="sx"
                aria-label={
                  pausado
                    ? t("lalia.ditado.painel.retomar")
                    : t("lalia.ditado.painel.pausar")
                }
                onClick={() =>
                  pausado ? commands.vozRetomar() : commands.vozPausar()
                }
              >
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  {pausado ? (
                    <path d="M5 3.5 L12 8 L5 12.5 Z" fill="currentColor" />
                  ) : (
                    <path
                      d="M5 4 V12 M11 4 V12"
                      stroke="currentColor"
                      strokeWidth="2"
                      strokeLinecap="round"
                    />
                  )}
                </svg>
              </button>
              <button
                className="sveloc"
                aria-label={t("lalia.ditado.painel.velocidade")}
                onClick={cicloVelocidade}
              >
                {`${velocidade}×`}
              </button>
              <button
                className="sx"
                aria-label={t("lalia.ditado.painel.parar")}
                onClick={() => commands.vozParar()}
              >
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <rect
                    x="4.5"
                    y="4.5"
                    width="7"
                    height="7"
                    rx="1"
                    fill="currentColor"
                  />
                </svg>
              </button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  // ---- Minimal overlay: exactly one row at a time — waveform (recording), or a
  // spinner + label (transcribing / processing). Never both. The pill animates its
  // width between them; the cancel button is in both rows so it stays put.
  const working = state === "transcribing" || state === "processing";
  const workLabel =
    state === "processing" ? t("overlay.processing") : transcribingLabel;

  return (
    <div
      dir={direction}
      className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
    >
      {noticeProbe}
      {menuModos}
      <div
        className={`scard compact ${working && isVisible ? "cworking" : ""} ${noticeClass}`}
        style={shownNotice ? { width: noticeWidth } : undefined}
        onClick={dismissNotice}
      >
        {shownNotice
          ? noticeRow
          : working
            ? workingRow(workLabel, true)
            : listeningRow(false, true)}
      </div>
    </div>
  );
};

export default RecordingOverlay;
