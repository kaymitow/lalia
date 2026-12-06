import { useSettings } from "@/hooks/useSettings";
import type { DitadoConfig } from "@/bindings";

/** A configuração do ditado (dicionário, snippets, limpeza, IA) e como gravar uma parte dela. */
export const useDitado = () => {
  const { settings, updateSetting } = useSettings();
  const ditado = settings?.ditado ?? null;
  const salvar = (parte: Partial<DitadoConfig>) =>
    ditado
      ? updateSetting("ditado", { ...ditado, ...parte })
      : Promise.resolve();
  return { ditado, salvar };
};
