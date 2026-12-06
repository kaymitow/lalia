// Run: bun src/lib/utils/historyStats.test.ts
import assert from "node:assert";
import { historyStats, isDictation } from "./historyStats";

const entry = (
  transcription_text: string,
  source_name: string | null = null,
  post_processed_text: string | null = null,
) => ({ transcription_text, source_name, post_processed_text });

assert.deepEqual(historyStats([]), { words: 0, minutesSaved: 0 });
// Blank transcripts and transcribed files don't count.
assert.deepEqual(historyStats([entry("  "), entry("um dois", "aula.mp3")]), {
  words: 0,
  minutesSaved: 0,
});
// The text that was pasted is the one counted.
assert.equal(
  historyStats([entry("é  coração\nnão", null, "coração, não.")]).words,
  2,
);
assert.deepEqual(historyStats([entry("oi ".repeat(520))]), {
  words: 520,
  minutesSaved: 9,
});
assert.equal(isDictation(entry("oi")), true);
