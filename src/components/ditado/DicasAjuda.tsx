// zera as dicas de primeiro uso (ver `DicaUso`).
import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../ui/SettingsGroup";
import { SettingContainer } from "../ui/SettingContainer";
import { Button } from "../ui/Button";
import { useDitado } from "./useDitado";

export const DicasAjuda: React.FC = () => {
  const { t } = useTranslation();
  const { ditado, salvar } = useDitado();
  if (!ditado) return null;
  return (
    <SettingsGroup
      title={t("lalia.dicas.ajuda.titulo")}
      description={t("lalia.dicas.ajuda.descricao")}
    >
      <SettingContainer
        title={t("lalia.dicas.ajuda.mostrar")}
        description=""
        grouped={true}
      >
        <Button
          size="sm"
          variant="secondary"
          disabled={ditado.dicas_vistas.length === 0}
          onClick={() => salvar({ dicas_vistas: [] })}
        >
          {t("lalia.dicas.ajuda.mostrar")}
        </Button>
      </SettingContainer>
    </SettingsGroup>
  );
};
