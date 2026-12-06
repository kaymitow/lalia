import type { TFunction } from "i18next";
import { platform } from "@tauri-apps/plugin-os";
import type { NoticeCode } from "@/bindings";

interface NoticeDisplay {
  title: string;
  // Without one, the Live overlay shows the notice's detail instead.
  explanation?: (t: TFunction) => string;
}

const NOTICE_DISPLAY: Record<NoticeCode, NoticeDisplay> = {
  TranscriptionFailed: {
    title: "errors.transcriptionFailedTitle",
  },
  PasteFailed: {
    title: "errors.pasteFailedTitle",
    explanation: (t) => t("errors.pasteFailed"),
  },
  PasteBlockedElevated: {
    title: "errors.pasteBlockedElevatedTitle",
    explanation: (t) => t("errors.pasteBlockedElevated"),
  },
  NoMicrophone: {
    title: "errors.noInputDeviceTitle",
    explanation: (t) => t("errors.noInputDevice"),
  },
  MicrophoneSilent: {
    title: "errors.microphoneSilentTitle",
    explanation: (t) => t("errors.microphoneSilent"),
  },
  MicPermissionDenied: {
    title: "errors.micPermissionDeniedTitle",
    explanation: (t) =>
      t(`errors.micPermissionDenied.${platform()}`, {
        defaultValue: t("errors.micPermissionDenied.generic"),
      }),
  },
  RecordingFailed: {
    title: "errors.recordingFailedTitle",
  },
  ModelLoadFailed: {
    title: "errors.modelLoadFailedTitle",
    explanation: (t) => t("errors.modelLoadFailed"),
  },
  NoModelSelected: {
    title: "errors.noModelSelectedTitle",
    explanation: (t) => t("errors.noModelSelected"),
  },
  PostProcessFailed: {
    title: "errors.postProcessFailedTitle",
    explanation: (t) => t("errors.postProcessFailed"),
  },
  FileTranscriptionFailed: {
    title: "errors.fileTranscriptionFailedTitle",
  },
  CleanupRefused: {
    title: "errors.cleanupRefusedTitle",
    explanation: (t) => t("errors.cleanupRefused"),
  },
  AiFailed: {
    title: "errors.aiFailedTitle",
    explanation: (t) => t("errors.aiFailed"),
  },
  NoteSaveFailed: {
    title: "errors.noteSaveFailedTitle",
  },
  NoSelection: {
    title: "errors.noSelectionTitle",
    explanation: (t) => t("errors.noSelection"),
  },
  RevisionCopied: {
    title: "errors.revisionCopiedTitle",
    explanation: (t) => t("errors.revisionCopied"),
  },
  AiNoAnswer: {
    title: "errors.aiNoAnswerTitle",
    explanation: (t) => t("errors.aiNoAnswer"),
  },
  WrongLanguage: {
    title: "errors.wrongLanguageTitle",
    explanation: (t) => t("errors.wrongLanguage"),
  },
  FilePostProcessFailed: {
    title: "errors.filePostProcessFailedTitle",
    explanation: (t) => t("errors.filePostProcessFailed"),
  },
  LegendaFalhou: {
    title: "errors.legendaFalhouTitle",
    explanation: (t) => t("errors.legendaFalhou"),
  },
  EiLiaStopped: {
    title: "errors.eiLiaStoppedTitle",
    explanation: (t) => t("errors.eiLiaStopped"),
  },
};

export const noticeDisplay = (code: NoticeCode) => NOTICE_DISPLAY[code];
