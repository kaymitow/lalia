import type { HistoryEntry } from "@/bindings";

// ponytail: averages for an ordinary typist and a relaxed speaker; measure the
// recordings' real length if the estimate ever needs to be personal.
const TYPING_WPM = 40;
const SPEAKING_WPM = 130;

type Entry = Pick<
  HistoryEntry,
  "transcription_text" | "post_processed_text" | "source_name"
>;

export const entryText = (entry: Entry): string =>
  (entry.post_processed_text ?? entry.transcription_text).trim();

/** A dictation with text. Transcribed files saved nobody any typing. */
export const isDictation = (entry: Entry): boolean =>
  entry.source_name === null && entryText(entry) !== "";

/** Minutes of typing that dictating this many words saved. */
export const minutesSaved = (words: number) =>
  Math.round(words / TYPING_WPM - words / SPEAKING_WPM);

/** Words dictated and the minutes of typing they saved. */
export const historyStats = (entries: Entry[]) => {
  const words = entries
    .filter(isDictation)
    .reduce((sum, entry) => sum + entryText(entry).split(/\s+/).length, 0);
  return {
    words,
    minutesSaved: minutesSaved(words),
  };
};
