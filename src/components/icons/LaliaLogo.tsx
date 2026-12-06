import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { events, type EstadoLeitor } from "@/bindings";
import LaliaMark from "./LaliaMark";

// A name, so never translated.
const NAME = "Lalia";

/** o app está gravando ou lendo agora? (as barras da marca balançam só aí) */
export const useAtividade = (): boolean => {
  const [gravando, setGravando] = useState(false);
  const [lendo, setLendo] = useState(false);
  useEffect(() => {
    const parar = [
      events.recordingStateEvent.listen(({ payload }) =>
        setGravando(payload.phase === "started" || payload.phase === "locked"),
      ),
      listen<EstadoLeitor>("voz-leitor", ({ payload }) =>
        setLendo(
          payload.estado === "lendo" || payload.estado === "sintetizando",
        ),
      ),
    ];
    return () => {
      parar.forEach((p) => p.then((fn) => fn()));
    };
  }, []);
  return gravando || lendo;
};

/** The mark beside the name. */
const LaliaLogo = ({
  className = "",
  animada = false,
}: {
  className?: string;
  animada?: boolean;
}) => (
  <span className={`inline-flex items-center gap-2 ${className}`}>
    <LaliaMark
      width={40}
      animada={animada}
      className="shrink-0 text-logo-primary"
    />
    <span className="font-display text-[28px] leading-none font-semibold tracking-[-0.02em] text-text">
      {NAME}
    </span>
  </span>
);

export default LaliaLogo;
