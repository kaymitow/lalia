// Regressão: um hook depois do retorno antecipado da pílula faz o React lançar
// "Rendered more hooks" ao aparecer, e a pílula some. Rodar: bun run test:hooks
import { readFileSync } from "node:fs";

const src = readFileSync(
  new URL("./RecordingOverlay.tsx", import.meta.url),
  "utf8",
);
const corte = src.indexOf("if (!isVisible && !shownNotice) return null;");
if (corte < 0) throw new Error("retorno antecipado não encontrado");
const depois = src.slice(corte);
const hook = depois.match(
  /\buse(Effect|LayoutEffect|State|Ref|Memo|Callback)\(/,
);
if (hook) throw new Error(`hook após o retorno antecipado: ${hook[0]}`);
console.log("ok: nenhum hook após o retorno antecipado");
