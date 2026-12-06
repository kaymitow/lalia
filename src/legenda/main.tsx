// a janela da legenda ao vivo.
import React from "react";
import ReactDOM from "react-dom/client";
import Legenda from "./Legenda";
import "@/i18n";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Legenda />
  </React.StrictMode>,
);
