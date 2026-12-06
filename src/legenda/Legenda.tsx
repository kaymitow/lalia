import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";

/** A faixa da legenda ao vivo: as duas últimas falas, a mais nova embaixo. */
export default function Legenda() {
  const { t } = useTranslation();
  const [falas, setFalas] = useState<string[]>([]);

  useEffect(() => {
    const parar = listen<string>("legenda-texto", (e) =>
      setFalas((antes) => [...antes, e.payload].slice(-2)),
    );
    return () => {
      parar.then((f) => f());
    };
  }, []);

  return (
    <div className="faixa">
      <div className="linhas">
        {falas.length > 0 ? (
          <span>{falas.join(" ")}</span>
        ) : (
          <span className="ouvindo">{t("lalia.legenda.ouvindo")}</span>
        )}
      </div>
    </div>
  );
}
