// dados da tela Início. Só o que o app já guarda: histórico, atalhos, livros,
// motor de voz, modelo de ditado e pareamento da extensão. Nada novo é gravado para isso.
import { useCallback, useEffect, useRef, useState } from "react";
import {
  commands,
  events,
  type Contadores,
  type EstadoMotor,
  type HistoryEntry,
  type ResumoLivro,
} from "@/bindings";
import {
  historyStats,
  isDictation,
  minutesSaved,
} from "@/lib/utils/historyStats";

const PAGE_SIZE = 100;
const DIA = 24 * 60 * 60;

const loadHistory = async (): Promise<HistoryEntry[]> => {
  const all: HistoryEntry[] = [];
  for (;;) {
    const page = await commands.getHistoryEntries(
      all[all.length - 1]?.id ?? null,
      PAGE_SIZE,
    );
    if (page.status !== "ok") throw new Error(page.error);
    all.push(...page.data.entries);
    if (!page.data.has_more || page.data.entries.length === 0) return all;
  }
};

/** Palavras e minutos poupados, esta semana e no total, e as palavras de cada um dos 7 últimos dias. */
export const estatisticas = (entries: HistoryEntry[], agora: number) => {
  const ditados = entries.filter(isDictation);
  const semana = ditados.filter((e) => agora - e.timestamp < 7 * DIA);
  const dias = Array.from({ length: 7 }, () => 0);
  for (const e of semana) {
    // Relógio que voltou no tempo: o ditado "do futuro" conta como hoje.
    const dia = Math.min(
      6,
      Math.max(0, Math.floor((agora - e.timestamp) / DIA)),
    );
    dias[6 - dia] += historyStats([e]).words;
  }
  return {
    semana: historyStats(semana),
    total: historyStats(ditados),
    dias,
  };
};

/** O mesmo resumo, pelos contadores que o app guarda com o histórico desligado (só números). */
export const estatisticasDosContadores = (c: Contadores) => ({
  semana: { words: c.semana, minutesSaved: minutesSaved(c.semana) },
  total: { words: c.total, minutesSaved: minutesSaved(c.total) },
  dias: c.dias,
});

/** Livro com geração começada mas não terminada: é o que a tela mostra com a porcentagem. */
export const livroEmAndamento = (livros: ResumoLivro[]) =>
  livros.find((l) => l.gerados > 0 && l.gerados < l.capitulos) ?? null;

export interface HomeData {
  entries: HistoryEntry[] | null;
  /** Com o histórico desligado: o que o Início conta no lugar do banco. */
  contadores: Contadores | null;
  historyFailed: boolean;
  voz: EstadoMotor | null;
  modeloPronto: boolean | null;
  livro: ResumoLivro | null;
  livroTemAlgum: boolean;
  pareada: boolean;
  recarregarVoz: () => Promise<void>;
}

/** Lê tudo o que a tela Início mostra e mantém o histórico atualizado. Sem histórico, o banco
 * não é lido: o resumo vem dos contadores. */
export const useHomeData = (guardaHistorico: boolean): HomeData => {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [contadores, setContadores] = useState<Contadores | null>(null);
  const [historyFailed, setHistoryFailed] = useState(false);
  const [voz, setVoz] = useState<EstadoMotor | null>(null);
  const [modeloPronto, setModeloPronto] = useState<boolean | null>(null);
  const [livros, setLivros] = useState<ResumoLivro[]>([]);
  const [pareada, setPareada] = useState(false);
  // A leitura mais nova ganha: uma resposta lenta não sobrescreve a de um ditado novo.
  const latest = useRef(0);

  const refreshHistory = useCallback(async () => {
    const request = ++latest.current;
    try {
      const loaded = await loadHistory();
      if (request !== latest.current) return;
      setEntries(loaded);
      setHistoryFailed(false);
    } catch (error) {
      console.error("Failed to load history:", error);
      if (request === latest.current) setHistoryFailed(true);
    }
  }, []);

  const recarregarVoz = useCallback(async () => {
    try {
      setVoz(await commands.vozEstadoMotor());
      setLivros(await commands.livroListar());
      setPareada(await commands.vozExtensaoPareada());
    } catch (error) {
      console.error("Failed to read voice status:", error);
    }
  }, []);

  useEffect(() => {
    if (!guardaHistorico) {
      // histórico desligado: nada do banco, só os contadores de palavras.
      latest.current++;
      setEntries([]);
      const lerContadores = () =>
        commands
          .ditadoContadores()
          .then(setContadores)
          .catch(() => {});
      void lerContadores();
      const unlisten = events.transcriptionCompleteEvent.listen(() => {
        void lerContadores();
      });
      return () => {
        unlisten.then((fn) => fn());
      };
    }
    void refreshHistory();
    const unlisten = events.historyUpdatePayload.listen(() => {
      void refreshHistory();
    });
    return () => {
      latest.current++;
      unlisten.then((fn) => fn());
    };
  }, [guardaHistorico, refreshHistory]);

  useEffect(() => {
    void recarregarVoz();
  }, [recarregarVoz]);

  // Enquanto a voz baixa, o estado atualiza a cada 2 segundos.
  const baixando = voz?.baixando ?? false;
  useEffect(() => {
    if (!baixando) return;
    const id = setInterval(() => void recarregarVoz(), 2000);
    return () => clearInterval(id);
  }, [baixando, recarregarVoz]);

  useEffect(() => {
    let cancelado = false;
    const conferir = async () => {
      try {
        const atual = await commands.getCurrentModel();
        const id = atual.status === "ok" ? atual.data : "";
        if (!id) {
          if (!cancelado) setModeloPronto(false);
          return;
        }
        const info = await commands.getModelInfo(id);
        if (!cancelado) {
          setModeloPronto(info.status === "ok" && !!info.data?.is_downloaded);
        }
      } catch {
        if (!cancelado) setModeloPronto(false);
      }
    };
    void conferir();
    return () => {
      cancelado = true;
    };
  }, []);

  return {
    entries,
    contadores,
    historyFailed,
    voz,
    modeloPronto,
    livro: livroEmAndamento(livros),
    livroTemAlgum: livros.length > 0,
    pareada,
    recarregarVoz,
  };
};
