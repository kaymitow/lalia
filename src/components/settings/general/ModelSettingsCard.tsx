import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { TranslateToEnglish } from "../TranslateToEnglish";
import { useModelStore } from "../../../stores/modelStore";
import type { ModelInfo } from "@/bindings";

export const ModelSettingsCard: React.FC = () => {
  const { t } = useTranslation();
  const { currentModel, models } = useModelStore();

  const currentModelInfo = models.find((m: ModelInfo) => m.id === currentModel);

  // the language picker moved up to the Languages group.
  const supportsTranslation = currentModelInfo?.supports_translation ?? false;

  // Don't render anything if no model is selected or no settings available
  if (!currentModel || !currentModelInfo || !supportsTranslation) {
    return null;
  }

  return (
    <SettingsGroup
      title={t("settings.modelSettings.title", {
        model: currentModelInfo.name,
      })}
    >
      <TranslateToEnglish descriptionMode="tooltip" grouped={true} />
    </SettingsGroup>
  );
};
