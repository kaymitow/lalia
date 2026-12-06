// Aviso de versão nova (opt-out, no máximo uma checagem por dia).
// Lê só a release mais recente pública do GitHub. Nenhum dado do usuário sai
// daqui: a requisição não leva identificador nem conta.
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import i18n from "@/i18n";
import { notify } from "@/stores/noticeStore";
import { ehMaisNova } from "@/lib/versao";

// Repositório público de onde saem as releases da Lalia.
export const REPO_ATUALIZACAO = "kaymitow/lalia";

const INTERVALO_MS = 24 * 60 * 60 * 1000;
// Guarda a hora da última tentativa, para não consultar a cada abertura.
const CHAVE_ULTIMA = "lalia.atualizacao.ultima";
const PAGINA_RELEASE = `https://github.com/${REPO_ATUALIZACAO}/releases/latest`;

function passouIntervalo(agora: number): boolean {
  try {
    const ultima = Number(localStorage.getItem(CHAVE_ULTIMA) ?? 0);
    return !(ultima > 0 && agora - ultima < INTERVALO_MS);
  } catch {
    // Sem armazenamento, checa mesmo assim: no máximo uma consulta por abertura.
    return true;
  }
}

/** Consulta a release e, se houver versão mais nova, deixa um aviso com link. */
export async function verificarAtualizacao(): Promise<void> {
  const agora = Date.now();
  if (!passouIntervalo(agora)) return;
  try {
    localStorage.setItem(CHAVE_ULTIMA, String(agora));
  } catch {
    // Sem armazenamento, o aviso ainda pode aparecer.
  }
  try {
    const resposta = await fetch(
      `https://api.github.com/repos/${REPO_ATUALIZACAO}/releases/latest`,
      { headers: { Accept: "application/vnd.github+json" } },
    );
    if (!resposta.ok) return;
    const dados: unknown = await resposta.json();
    const tag =
      typeof dados === "object" && dados !== null && "tag_name" in dados
        ? dados.tag_name
        : undefined;
    if (typeof tag !== "string") return;
    const atual = await getVersion();
    if (!ehMaisNova(tag, atual)) return;
    const versao = tag.trim().replace(/^v/, "");
    notify({
      key: "atualizacao",
      level: "warning",
      title: i18n.t("atualizacao.titulo", { versao }),
      detail: i18n.t("atualizacao.corpo"),
      action: {
        label: i18n.t("atualizacao.abrir"),
        // O link é montado aqui, não copiado da resposta.
        onClick: () => {
          openUrl(PAGINA_RELEASE).catch(console.error);
        },
      },
    });
  } catch {
    // Sem rede ou resposta estranha: tenta de novo na próxima abertura.
  }
}
