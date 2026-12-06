import { BARRAS, LAMBDA } from "./LaliaMark";

/** The tray icon drawn by src-tauri/icons/src/make-icons.py (same geometry: bolder λ, solid
 * bars); uses currentColor like a macOS template image. */
type TrayIconState = "idle" | "recording" | "transcribing";

const TrayIcon = ({
  state,
  size,
}: {
  state: TrayIconState;
  size: number | string;
}) => (
  <svg
    width={size}
    height={size}
    viewBox="13.75 -1 96 96"
    fill="currentColor"
    xmlns="http://www.w3.org/2000/svg"
  >
    <path
      d={LAMBDA}
      fill="none"
      stroke="currentColor"
      strokeWidth="9"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
    {state === "idle" &&
      BARRAS.map(([x, y, h]) => (
        <rect key={x} x={x - 1} y={y} width="8" height={h} rx="4" />
      ))}
    {state === "recording" && <circle cx="89" cy="51" r="15" />}
    {state === "transcribing" && (
      <path
        d="M76 62h.01M89 62h.01M102 62h.01"
        fill="none"
        stroke="currentColor"
        strokeWidth="9"
        strokeLinecap="round"
      />
    )}
  </svg>
);

export default TrayIcon;
