// tela Comandos de voz: tudo que dá para falar ao ditar, por categoria, com o selo de IA.
// A lista vem do lalia-core (comando `lalia_comandos_voz`); nome e descrição vêm das traduções.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ComandoVoz } from "@/bindings";
import { SettingsGroup } from "../ui/SettingsGroup";
import Badge from "@/components/ui/Badge";
import { DicaUso } from "@/components/ui/DicaUso";
import { useSettings } from "@/hooks/useSettings";

/** O idioma dos comandos: o "Idioma que você fala"; com "auto" ou sem comandos, o do aplicativo; senão pt (igual ao backend). */
export const linguaDosComandos = (
  falado: string | undefined,
  app: string | undefined,
): "pt" | "en" => {
  const curto = (c?: string) => c?.toLowerCase().split(/[-_]/)[0];
  return (
    (["pt", "en"] as const).find((l) => l === curto(falado)) ??
    (["pt", "en"] as const).find((l) => l === curto(app)) ??
    "pt"
  );
};

type ModoComandos = "ditado" | "prompt" | "ler" | "lia";

/** Pedidos que não estão no catálogo do lalia-core (revisão, nota e a Lia): nome em `lalia.comandos.extra.<id>`. */
type Extra = { id: string; precisaIa: boolean };

const GRUPOS: {
  modo: ModoComandos;
  categorias: string[];
  extras: Extra[];
}[] = [
  {
    modo: "ditado",
    categorias: ["pontuacao", "formatacao", "edicao", "ia"],
    extras: [{ id: "anota_isso", precisaIa: false }],
  },
  { modo: "prompt", categorias: [], extras: [] },
  {
    modo: "ler",
    categorias: ["leitura"],
    extras: [
      { id: "revisa_troca", precisaIa: false },
      { id: "revisa_apaga", precisaIa: false },
      { id: "revisa_tira", precisaIa: false },
      { id: "revisa_proxima", precisaIa: false },
      { id: "revisa_fim", precisaIa: false },
    ],
  },
  {
    modo: "lia",
    categorias: [],
    extras: [
      { id: "lia_abre", precisaIa: false },
      { id: "lia_fecha", precisaIa: false },
      { id: "lia_musica", precisaIa: false },
      { id: "lia_pausa", precisaIa: false },
      { id: "lia_volume", precisaIa: false },
      { id: "lia_le_isso", precisaIa: false },
      { id: "lia_lembrete", precisaIa: false },
      { id: "lia_memoria", precisaIa: false },
      { id: "lia_atalho", precisaIa: false },
      { id: "lia_reescreve", precisaIa: true },
      { id: "lia_pergunta", precisaIa: true },
    ],
  },
];

/** A lista única de comandos de voz (vazia até o app responder). */
export const useComandosVoz = (): ComandoVoz[] => {
  const [lista, setLista] = useState<ComandoVoz[]>([]);
  const { getSetting } = useSettings();
  // A lista sai na língua dos comandos: muda com o "Idioma que você fala".
  const falado = getSetting("selected_language");
  const app = getSetting("app_language");
  useEffect(() => {
    let vivo = true;
    commands
      .laliaComandosVoz()
      .then((l) => {
        if (vivo) setLista(l);
      })
      .catch(() => {});
    return () => {
      vivo = false;
    };
  }, [falado, app]);
  return lista;
};

export const ComandosVozSettings: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const lista = useComandosVoz();
  // Os exemplos dos pedidos fora do catálogo saem na língua dos comandos, não na da tela.
  const lng = linguaDosComandos(
    getSetting("selected_language"),
    getSetting("app_language"),
  );

  const selo = (precisaIa: boolean) =>
    precisaIa ? (
      <Badge variant="ia">{t("lalia.comandos.precisaIa")}</Badge>
    ) : (
      <Badge variant="ok">{t("lalia.comandos.semIa")}</Badge>
    );

  const linha = (
    id: string,
    frase: string,
    desc: string,
    precisaIa: boolean,
  ) => (
    <li
      key={id}
      className="flex flex-wrap items-start justify-between gap-3 px-5 py-3"
    >
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">
          {t("lalia.comandos.frase", { frase })}
        </p>
        <p className="mt-0.5 text-sm text-ink-2">{desc}</p>
      </div>
      {selo(precisaIa)}
    </li>
  );

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <DicaUso id="comandos" passos={4} />
      <SettingsGroup
        title={t("lalia.comandos.titulo")}
        description={t("lalia.comandos.descricao")}
      >
        {GRUPOS.map((g) => {
          const itens = lista.filter((c) => g.categorias.includes(c.categoria));
          return (
            <section
              key={g.modo}
              aria-label={t(`lalia.comandos.modos.${g.modo}.titulo`)}
            >
              <h3 className="px-5 pt-4 pb-1 text-xs font-medium tracking-wide text-ink-3 uppercase">
                {t(`lalia.comandos.modos.${g.modo}.titulo`)}
              </h3>
              <p className="px-5 pb-2 text-sm text-ink-2">
                {t(`lalia.comandos.modos.${g.modo}.descricao`)}
              </p>
              <ul className="divide-y divide-line">
                {itens.map((c) =>
                  linha(
                    c.id,
                    c.frase,
                    t(`lalia.comandos.desc.${c.id}`),
                    c.precisa_ia,
                  ),
                )}
                {g.extras.map((e) =>
                  linha(
                    e.id,
                    t(`lalia.comandos.extra.${e.id}.frase`, { lng }),
                    t(`lalia.comandos.extra.${e.id}.desc`),
                    e.precisaIa,
                  ),
                )}
              </ul>
            </section>
          );
        })}
      </SettingsGroup>
    </div>
  );
};
