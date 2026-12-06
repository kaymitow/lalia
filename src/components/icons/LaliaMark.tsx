// a marca da Lalia: o λ e quatro barras de voz, na grade de 120 x 90 do logo
// (src-tauri/icons/src/logo-lalia.svg). Com `animada` as barras balançam (CSS em App.css, que
// também as para com movimento reduzido).

export const LAMBDA = "M18 72 L38 22 L60 72 M38 22 L28 22";
/** Cada barra: x, y, altura e opacidade (largura 6). */
export const BARRAS = [
  [70, 40, 22, 1],
  [81, 30, 42, 0.75],
  [92, 38, 26, 0.55],
  [103, 44, 14, 0.35],
] as const;

const LaliaMark = ({
  width = 40,
  className = "",
  animada = false,
}: {
  width?: number;
  className?: string;
  animada?: boolean;
}) => (
  <svg
    width={width}
    height={(width * 62) / 100}
    viewBox="12 16 100 62"
    className={`lalia-marca ${animada ? "animada" : ""} ${className}`}
    aria-hidden="true"
    xmlns="http://www.w3.org/2000/svg"
  >
    <path
      d={LAMBDA}
      fill="none"
      stroke="currentColor"
      strokeWidth="7"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
    {BARRAS.map(([x, y, h, o]) => (
      <rect
        key={x}
        x={x}
        y={y}
        width="6"
        height={h}
        rx="3"
        fill="currentColor"
        opacity={o}
      />
    ))}
  </svg>
);

export default LaliaMark;
