// as telas do menu (menos Início e Depurar). Ficam num pedaço à parte, que o
// Sidebar carrega na primeira vez que uma delas abre, para o app abrir mais leve.
import React from "react";
import { DicionarioSettings } from "./ditado/DicionarioSettings";
import { SnippetsSettings } from "./ditado/SnippetsSettings";
import { PromptSettings } from "./ditado/PromptSettings";
import { LimpezaSettings } from "./ditado/LimpezaSettings";
import { useSettings } from "../hooks/useSettings";
import { GeneralSettings } from "./settings/general/GeneralSettings";
import { AdvancedSettings } from "./settings/advanced/AdvancedSettings";
import { Desinstalar } from "./settings/advanced/Desinstalar";
import { AboutSettings } from "./settings/about/AboutSettings";
import { PostProcessingSettings } from "./settings/post-processing/PostProcessingSettings";
import { ModelsSettings } from "./settings/models/ModelsSettings";
import {
  LeitorSettings,
  LivrosSettings,
  ExtensaoSettings,
  AgentesSettings,
} from "./voz";
import { ConversaSettings } from "./conversa/ConversaSettings";
import { LiaSettings } from "./lia/LiaSettings";
import { ComandosVozSettings } from "./comandos/ComandosVozSettings";
import { PastasSection } from "./pastas/PastasSection";

export { HistorySettings } from "./settings/history/HistorySettings";
export { AparenciaSettings } from "./aparencia/AparenciaSettings";

// telas que juntam duas ou mais antigas, empilhadas com espaço entre elas.
const Empilhadas: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <div className="flex w-full flex-col gap-10">{children}</div>
);

export const GeralTela: React.FC = () => (
  <Empilhadas>
    <GeneralSettings />
    <div className="max-w-3xl w-full mx-auto">
      <PastasSection />
    </div>
    {/* altura fixa para a tabela de modelos rolar por dentro, como na tela própria */}
    <div className="flex h-[calc(100vh-7rem)] min-h-[26rem] w-full flex-col">
      <ModelsSettings />
    </div>
  </Empilhadas>
);

export const LimpezaTela: React.FC = () => {
  const { settings } = useSettings();
  return (
    <Empilhadas>
      <LimpezaSettings />
      <PromptSettings />
      <ComandosVozSettings />
      {settings?.post_process_enabled ? <PostProcessingSettings /> : null}
    </Empilhadas>
  );
};

export const DicionarioTela: React.FC = () => (
  <Empilhadas>
    <DicionarioSettings />
    <SnippetsSettings />
  </Empilhadas>
);

export const LeitorTela: React.FC = () => (
  <Empilhadas>
    <LeitorSettings />
    {/* o Modo Conversa (desligado por padrão) fica nesta tela, por ser voz. */}
    <div className="max-w-3xl w-full mx-auto">
      <ConversaSettings />
    </div>
    {/* ferramentas, memória e atalhos de voz da Lia, logo abaixo da Conversa. */}
    <div className="max-w-3xl w-full mx-auto">
      <LiaSettings />
    </div>
    <LivrosSettings />
    <ExtensaoSettings />
  </Empilhadas>
);

export const AvancadoTela: React.FC = () => (
  <Empilhadas>
    <AdvancedSettings />
    <AgentesSettings />
    <AboutSettings />
    {/* zona de perigo, sempre por último */}
    <Desinstalar />
  </Empilhadas>
);
