// tela "Agentes": a Lalia fala quando um agente de código termina ou precisa de você.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { commands } from "@/bindings";
import { Button } from "../ui/Button";
import { SettingsGroup } from "../ui/SettingsGroup";

const exemploClaude = (exe: string) =>
  JSON.stringify(
    {
      hooks: {
        Stop: [
          {
            hooks: [
              { type: "command", command: `"${exe}" --falar "Terminei."` },
            ],
          },
        ],
        Notification: [
          {
            hooks: [
              {
                type: "command",
                command: `"${exe}" --falar "Preciso de você."`,
              },
            ],
          },
        ],
      },
    },
    null,
    2,
  );

// O notify do Codex acrescenta um JSON como último argumento; a Lalia ignora o excedente.
const exemploCodex = (exe: string) =>
  `notify = [${JSON.stringify(exe)}, "--falar", "O Codex terminou."]`;

const Bloco: React.FC<{ titulo: string; arquivo: string; codigo: string }> = ({
  titulo,
  arquivo,
  codigo,
}) => {
  const { t } = useTranslation();
  const [copiado, setCopiado] = useState(false);
  return (
    <div className="space-y-2 px-5 py-3">
      <div className="flex items-center justify-between gap-2">
        <div>
          <h3 className="text-sm font-semibold">{titulo}</h3>
          <p className="text-xs text-ink-2">{arquivo}</p>
        </div>
        <Button
          size="sm"
          variant="secondary"
          onClick={() =>
            writeText(codigo).then(() => {
              setCopiado(true);
              setTimeout(() => setCopiado(false), 2000);
            })
          }
        >
          {copiado
            ? t("lalia.voz.agentes.copiado")
            : t("lalia.voz.agentes.copiar")}
        </Button>
      </div>
      <pre className="overflow-x-auto rounded-lg border border-line bg-wash p-3 text-xs">
        {codigo}
      </pre>
    </div>
  );
};

export const AgentesSettings: React.FC = () => {
  const { t } = useTranslation();
  const [exe, setExe] = useState("lalia");

  useEffect(() => {
    commands.vozCaminhoExe().then(setExe);
  }, []);

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup
        title={t("lalia.voz.agentes.titulo")}
        description={t("lalia.voz.agentes.descricao")}
      >
        <div className="space-y-2 px-5 py-3 text-sm">
          <pre className="overflow-x-auto rounded-lg border border-line bg-wash p-3 text-xs">{`"${exe}" --falar "texto"\n"${exe}" --parar`}</pre>
          <div className="flex gap-2">
            <Button
              size="sm"
              onClick={() => commands.vozLer(t("lalia.voz.agentes.teste"))}
            >
              {t("lalia.voz.agentes.testar")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => commands.vozParar()}
            >
              {t("lalia.voz.agentes.parar")}
            </Button>
          </div>
        </div>
        <Bloco
          titulo={t("lalia.voz.agentes.claude")}
          arquivo={t("lalia.voz.agentes.claudeArquivo")}
          codigo={exemploClaude(exe)}
        />
        <Bloco
          titulo={t("lalia.voz.agentes.codex")}
          arquivo={t("lalia.voz.agentes.codexArquivo")}
          codigo={exemploCodex(exe)}
        />
      </SettingsGroup>
    </div>
  );
};
