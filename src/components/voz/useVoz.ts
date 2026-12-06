// estado compartilhado das telas de voz.
import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { commands, type VozConfig } from "@/bindings";

/** Último valor de um evento do backend (`voz-progresso`, `voz-leitor`, `voz-livro`). */
export function useEvento<T>(nome: string, inicial: T): T {
  const [valor, setValor] = useState<T>(inicial);
  useEffect(() => {
    const parar = listen<T>(nome, (e) => setValor(e.payload));
    return () => {
      parar.then((f) => f());
    };
  }, [nome]);
  return valor;
}

/** Configuração de voz, lida e salva pelos comandos próprios (não pela store de configurações). */
export function useVozConfig() {
  const [config, setConfig] = useState<VozConfig | null>(null);
  const [erro, setErro] = useState<string | null>(null);

  useEffect(() => {
    commands.vozObterConfig().then(setConfig, (e) => setErro(String(e)));
  }, []);

  const salvar = useCallback(
    async (parcial: Partial<VozConfig>) => {
      if (!config) return;
      const nova = { ...config, ...parcial };
      setConfig(nova);
      const r = await commands.vozSalvarConfig(nova);
      setErro(r.status === "error" ? r.error : null);
    },
    [config],
  );

  return { config, salvar, erro };
}

export const errorMessage = (e: unknown) =>
  e instanceof Error ? e.message : String(e);
