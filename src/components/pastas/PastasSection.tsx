// "Onde ficam seus arquivos": a pasta escolhida, os botões "Abrir pasta" e a troca de raiz.
// Pode ser colocada em qualquer tela de configurações; não depende de outros componentes da tela.
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { commands, type InfoPastas } from "@/bindings";
import { Button } from "../ui/Button";
import { SettingsGroup } from "../ui/SettingsGroup";

export function PastasSection() {
  const { t } = useTranslation();
  const [info, setInfo] = useState<InfoPastas | null>(null);
  const [erro, setErro] = useState<string | null>(null);

  const carregar = useCallback(async () => {
    setInfo(await commands.pastasInfo());
  }, []);

  useEffect(() => {
    carregar().catch(console.error);
  }, [carregar]);

  const definir = async (raiz: string | null) => {
    const r = await commands.pastasDefinirRaiz(raiz);
    if (r.status === "ok") {
      setInfo(r.data);
      setErro(null);
    } else {
      setErro(
        t(
          r.error === "ocupada"
            ? "lalia.pastas.ocupada"
            : "lalia.pastas.invalida",
        ),
      );
    }
  };

  const escolher = async () => {
    const p = await open({ directory: true });
    if (typeof p === "string") await definir(p);
  };

  const abrir = async (pasta: string) => {
    const r = await commands.ditadoAbrirPasta(pasta);
    if (r.status === "error") setErro(t("lalia.pastas.erroAbrir"));
  };

  if (!info) return null;

  const pastas: [string, string][] = [
    [t("lalia.pastas.livros"), info.livros],
    [t("lalia.pastas.notas"), info.notas],
  ];

  return (
    <SettingsGroup
      title={t("lalia.pastas.titulo")}
      description={t("lalia.pastas.descricao")}
    >
      <div className="space-y-3 px-5 py-3">
        <div className="space-y-1">
          <p className="text-sm font-semibold">{t("lalia.pastas.atual")}</p>
          <code className="block truncate text-xs">{info.raiz}</code>
          {info.personalizada && (
            <p className="text-xs text-ink-2">
              {t("lalia.pastas.padrao")}: <code>{info.padrao}</code>
            </p>
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            variant="secondary"
            onClick={() => abrir(info.raiz)}
          >
            {t("lalia.pastas.abrir")}
          </Button>
          <Button size="sm" variant="secondary" onClick={escolher}>
            {t("lalia.pastas.escolher")}
          </Button>
          {info.personalizada && (
            <Button size="sm" variant="secondary" onClick={() => definir(null)}>
              {t("lalia.pastas.voltarPadrao")}
            </Button>
          )}
        </div>
        <ul className="divide-y divide-line rounded-lg border border-line">
          {pastas.map(([nome, pasta]) => (
            <li
              key={nome}
              className="flex items-center justify-between gap-2 px-3 py-2 text-sm"
            >
              <span className="font-semibold">{nome}</span>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => abrir(pasta)}
              >
                {t("lalia.pastas.abrir")}
              </Button>
            </li>
          ))}
        </ul>
        <p className="text-xs text-ink-2">{t("lalia.pastas.aviso")}</p>
        {erro && <p className="text-sm text-error">{erro}</p>}
      </div>
    </SettingsGroup>
  );
}
