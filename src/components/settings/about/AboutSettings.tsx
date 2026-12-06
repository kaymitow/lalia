import React, { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { TextLink } from "../../ui/TextLink";
import { AppDataDirectory } from "../AppDataDirectory";
import { AppLanguageSelector } from "../AppLanguageSelector";
import { ThemeSelector } from "../ThemeSelector";
import { LogDirectory } from "../debug";

const CREDITS = {
  handy: "https://github.com/cjpais/Handy",
  transcribe: "https://github.com/handy-computer/transcribe.cpp",
  parakeet: "https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3",
} as const;

export const AboutSettings: React.FC = () => {
  const { t } = useTranslation();
  const [version, setVersion] = useState("");

  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch((error) => console.error("Failed to get app version:", error));
  }, []);

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.about.title")}>
        <AppLanguageSelector descriptionMode="tooltip" grouped={true} />
        <ThemeSelector descriptionMode="tooltip" grouped={true} />
        <SettingContainer
          title={t("settings.about.version.title")}
          description={t("settings.about.version.description")}
          grouped={true}
        >
          {/* eslint-disable-next-line i18next/no-literal-string */}
          <span className="text-sm font-mono">v{version}</span>
        </SettingContainer>
        <AppDataDirectory descriptionMode="tooltip" grouped={true} />
        <LogDirectory grouped={true} />
      </SettingsGroup>

      <SettingsGroup title={t("settings.about.acknowledgments.title")}>
        {(Object.keys(CREDITS) as (keyof typeof CREDITS)[]).map((id) => (
          <div key={id} className="px-5 py-3 text-sm">
            <TextLink onClick={() => openUrl(CREDITS[id]).catch(console.error)}>
              {t(`settings.about.acknowledgments.${id}.title`)}
            </TextLink>
            <p className="text-ink-2">
              {t(`settings.about.acknowledgments.${id}.details`)}
            </p>
          </div>
        ))}
      </SettingsGroup>
      <p className="px-1 text-sm text-ink-2">{t("settings.about.license")}</p>
    </div>
  );
};
