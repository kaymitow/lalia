// aplica a Aparência no <html> como atributos (data-*). Cor de destaque e contraste
// estão em styles/theme.css (valem também na pílula); fonte, tamanho e densidade em App.css.
// Cada escolha no padrão tira o atributo, então vale o visual base.
import type { AparenciaConfig } from "@/bindings";

export const PADRAO_APARENCIA: AparenciaConfig = {
  destaque: "laranja",
  contraste: false,
  fonte: "padrao",
  tamanho: "normal",
  densidade: "confortavel",
  animacao_pilula: "barras",
  pilula_tamanho: "normal",
};

/** Cores de destaque: o laranja é o padrão da marca; os outros são trocados em theme.css. */
export const DESTAQUES: Record<string, string> = {
  laranja: "#b8502f",
  azul: "#2563a8",
  verde: "#2f6b57",
  roxo: "#6b4a9b",
};

// A janela e a pílula dividem o localStorage: a última Aparência vale antes das configurações
// chegarem, então nenhuma das duas abre piscando no visual padrão.
const CHAVE = "lalia.aparencia";

/** A última Aparência aplicada nesta máquina (ou nada). */
export const aparenciaGuardada = (): AparenciaConfig | undefined => {
  try {
    const s = localStorage.getItem(CHAVE);
    return s ? (JSON.parse(s) as AparenciaConfig) : undefined;
  } catch {
    return undefined;
  }
};

/** Aplica a Aparência no documento e a guarda para a próxima abertura. Sem cfg, usa o padrão. */
export const aplicarAparencia = (cfg: AparenciaConfig | undefined): void => {
  const a = { ...PADRAO_APARENCIA, ...cfg };
  const root = document.documentElement.dataset;
  const marcar = (nome: string, valor: string | null) => {
    if (valor === null) delete root[nome];
    else root[nome] = valor;
  };
  marcar("destaque", a.destaque === "laranja" ? null : a.destaque);
  marcar("contraste", a.contraste ? "alto" : null);
  marcar("fonte", a.fonte === "padrao" ? null : a.fonte);
  marcar("tamanho", a.tamanho === "normal" ? null : a.tamanho);
  marcar("densidade", a.densidade === "compacta" ? "compacta" : null);
  try {
    localStorage.setItem(CHAVE, JSON.stringify(a));
  } catch {
    // Sem armazenamento: só não abre já com a Aparência certa.
  }
};
