import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface UpdateChecksToggleProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

// Aviso de versão nova ligado por padrão. Desligado, nada é consultado.
export const UpdateChecksToggle: React.FC<UpdateChecksToggleProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    const enabled = getSetting("update_checks_enabled") ?? true;

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(value) => updateSetting("update_checks_enabled", value)}
        isUpdating={isUpdating("update_checks_enabled")}
        label={t("settings.advanced.updateCheck.label")}
        description={t("settings.advanced.updateCheck.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  },
);
