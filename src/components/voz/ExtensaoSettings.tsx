// tela "Extensão": código de pareamento da extensão do navegador.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { Button } from "../ui/Button";
import { SettingsGroup } from "../ui/SettingsGroup";
import { DicaUso } from "@/components/ui/DicaUso";

const VALIDADE_S = 120;

export const ExtensaoSettings: React.FC = () => {
  const { t } = useTranslation();
  const [pareada, setPareada] = useState(false);
  const [codigo, setCodigo] = useState<string | null>(null);
  const [resta, setResta] = useState(0);

  useEffect(() => {
    commands.vozExtensaoPareada().then(setPareada);
  }, []);

  // Contagem do código; a cada 2 s confere se a extensão já pareou.
  useEffect(() => {
    if (!codigo) return;
    const fim = Date.now() + VALIDADE_S * 1000;
    const id = setInterval(() => {
      const r = Math.max(0, Math.round((fim - Date.now()) / 1000));
      setResta(r);
      if (r === 0) setCodigo(null);
      else if (r % 2 === 0)
        commands
          .vozExtensaoPareada()
          .then((p) => p && (setPareada(true), setCodigo(null)));
    }, 1000);
    return () => clearInterval(id);
  }, [codigo]);

  const gerar = async () => {
    setCodigo(await commands.vozNovoCodigo());
    setResta(VALIDADE_S);
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <DicaUso id="extensao" passos={4} />
      <SettingsGroup
        title={t("lalia.voz.extensao.titulo")}
        description={t("lalia.voz.extensao.descricao")}
      >
        <div className="space-y-3 px-5 py-3 text-sm">
          <p>
            {pareada
              ? t("lalia.voz.extensao.pareada")
              : t("lalia.voz.extensao.naoPareada")}
          </p>
          {codigo && (
            <div role="status" className="space-y-1">
              <p className="font-mono text-3xl font-semibold tracking-[0.3em]">
                {codigo}
              </p>
              <p className="text-ink-2">
                {t("lalia.voz.extensao.vale", { s: resta })}
              </p>
            </div>
          )}
          <div className="flex gap-2">
            <Button size="sm" onClick={gerar}>
              {pareada
                ? t("lalia.voz.extensao.novoCodigo")
                : t("lalia.voz.extensao.gerar")}
            </Button>
            {pareada && (
              <Button
                size="sm"
                variant="danger-ghost"
                onClick={async () => {
                  await commands.vozDesparear();
                  setPareada(false);
                }}
              >
                {t("lalia.voz.extensao.desparear")}
              </Button>
            )}
          </div>
          <ol className="list-decimal space-y-1 ps-5 text-ink-2">
            <li>{t("lalia.voz.extensao.passo1")}</li>
            <li>{t("lalia.voz.extensao.passo2")}</li>
            <li>{t("lalia.voz.extensao.passo3")}</li>
          </ol>
          <p className="text-ink-2">{t("lalia.voz.extensao.seguranca")}</p>
        </div>
      </SettingsGroup>
    </div>
  );
};
