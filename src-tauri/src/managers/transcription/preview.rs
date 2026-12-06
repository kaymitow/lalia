//! Live preview for a model that does not stream: while the recording goes,
//! the audio so far is decoded now and then and shown in the overlay. The
//! preview text never reaches the paste, history or notices; the final
//! transcription runs exactly as it would without a preview.

use std::time::{Duration, Instant};

use log::{debug, info};
use transcribe_cpp::RunOptions;

use super::{emit_stream_text, PreviewScript, RunSetup, TranscriptionManager};
use crate::engine_supervisor::LoadedInfo;
use crate::settings::AppSettings;

/// Shortest wait between two previews.
const MIN_INTERVAL: Duration = Duration::from_millis(700);
/// Most audio one preview decodes: 8 s at 16 kHz. Older text is kept as
/// committed, so the cost of a preview stops growing with the recording.
const WINDOW_SAMPLES: usize = 8 * 16_000;
/// No audio for this long is a pause: the window gets a last decode and its
/// text is committed, so the next window starts at the next phrase.
const PAUSE: Duration = Duration::from_millis(400);
/// A preview decoding when the recording stops holds the final run up until
/// it ends (the engine runs one thing at a time and can only stop a run by
/// killing its worker, which would cost a model reload). A preview whose
/// estimated cost goes over this is skipped, not the whole recording's
/// previews: the window shrinks at the next pause or roll-over and the
/// estimate with it.
/// ponytail: a fixed budget, not measured per machine; a stop that lands
/// during one decode still waits for it.
const MAX_DECODE: Duration = Duration::from_millis(1500);

/// Whether the next preview fits the budget: the cost of the last decode,
/// scaled to the window it would decode now.
fn affordable(last_decode: Duration, last_window: usize, window: usize) -> bool {
    last_window == 0 || last_decode.mul_f64(window as f64 / last_window as f64) <= MAX_DECODE
}

/// Whether the window closes: it holds audio and none has come for a pause.
fn closes_window(window_len: usize, since_feed: Duration) -> bool {
    window_len > 0 && since_feed >= PAUSE
}

/// Whether a preview is due: there is audio not yet decoded, and the wait
/// since the last preview is at least the minimum or twice what that preview
/// took, whichever is longer. A slow model thus spends at most half its time
/// on previews.
fn due(unseen_samples: usize, since_last: Duration, last_decode: Duration) -> bool {
    unseen_samples > 0 && since_last >= MIN_INTERVAL.max(last_decode * 2)
}

/// Whether `incoming` more samples would overflow the window, so the text
/// shown so far is committed and the window starts again.
fn overflows(window_len: usize, incoming: usize) -> bool {
    window_len > 0 && window_len + incoming > WINDOW_SAMPLES
}

/// Joins two pieces of preview text with a space, skipping an empty side.
fn join(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a} {b}"),
    }
}

/// One recording's preview decoder. Lives on the stream worker thread.
pub(super) struct LivePreview {
    setup: RunSetup,
    model_id: String,
    script: PreviewScript,
    /// The audio of the current window, at most `WINDOW_SAMPLES`.
    window: Vec<f32>,
    /// Samples pushed since the last decode.
    unseen: usize,
    /// Text of the windows that have rolled over.
    committed: String,
    /// Text of the current window, from its last decode.
    tentative: String,
    last_decode: Duration,
    /// Length of the window that last decode ran on.
    last_window: usize,
    last_at: Instant,
    /// When audio last arrived.
    last_feed: Instant,
}

impl LivePreview {
    /// Sets up previews for the loaded model. Previews run with the language
    /// the settings give without detecting it from audio, so they never touch
    /// the final run's language decision.
    pub(super) fn begin(
        tm: &TranscriptionManager,
        settings: &AppSettings,
        info: &LoadedInfo,
        model_id: &str,
    ) -> Self {
        let plan = tm.language_plan(settings, model_id, info);
        let setup = tm.setup_for(info, settings, &plan, &[]);
        let output_language = setup.output_language(settings, None);
        Self {
            setup,
            model_id: model_id.to_string(),
            script: PreviewScript::new(settings.chinese_script, &output_language),
            window: Vec::new(),
            unseen: 0,
            committed: String::new(),
            tentative: String::new(),
            last_decode: Duration::ZERO,
            last_window: 0,
            last_at: Instant::now(),
            last_feed: Instant::now(),
        }
    }

    /// Closes the window: its text is committed and the next one starts empty.
    fn close_window(&mut self) {
        self.committed = join(&self.committed, &self.tentative);
        self.tentative.clear();
        self.window.clear();
    }

    /// Adds recorded audio. Its decode waits for [`maybe_decode`](Self::maybe_decode).
    pub(super) fn push(&mut self, pcm: &[f32]) {
        if overflows(self.window.len(), pcm.len()) {
            self.close_window();
        }
        self.window.extend_from_slice(pcm);
        if self.window.len() > WINDOW_SAMPLES {
            let cut = self.window.len() - WINDOW_SAMPLES;
            self.window.drain(..cut);
        }
        self.unseen += pcm.len();
        self.last_feed = Instant::now();
    }

    /// Decodes the window and emits its text, if a preview is due; at a pause
    /// it decodes the window a last time and closes it. A failed preview is
    /// dropped silently: the final run does not depend on it.
    pub(super) fn maybe_decode(&mut self, tm: &TranscriptionManager, now: Instant) {
        let paused = closes_window(self.window.len(), now.duration_since(self.last_feed));
        let due_now = due(
            self.unseen,
            now.duration_since(self.last_at),
            self.last_decode,
        );
        if !due_now && !paused {
            return;
        }
        if self.unseen == 0 {
            // Already decoded to its end: only the pause is left to do.
            self.close_window();
            return;
        }
        if !affordable(self.last_decode, self.last_window, self.window.len()) {
            info!(
                "Live preview skipped: a {:.1} s window would take about {:?} (limit {:?})",
                self.window.len() as f32 / 16_000.0,
                self.last_decode
                    .mul_f64(self.window.len() as f64 / self.last_window as f64),
                MAX_DECODE
            );
            // Forget some of the cost, so a one-off slow decode (a warm-up)
            // does not silence the previews for good.
            self.last_decode = self.last_decode.mul_f64(0.75);
            self.last_at = now;
            if paused {
                self.close_window();
            }
            return;
        }
        let started = Instant::now();
        let pcm = self.window.clone();
        self.last_window = pcm.len();
        self.unseen = 0;
        let run: &RunOptions = &self.setup.run_options;
        let result = tm.run_batch(tm.engine.cancel_mark(), pcm, run, &self.model_id);
        self.last_decode = started.elapsed();
        self.last_at = Instant::now();
        match result {
            Ok(transcript) => {
                self.tentative = transcript.text.trim().to_string();
                if paused {
                    self.close_window();
                }
                // The stop came during this decode: the overlay now shows the
                // final run working, so this text is not shown over it.
                if tm.router.is_open() {
                    let (committed, tentative) =
                        self.script.convert(&self.committed, &self.tentative);
                    emit_stream_text(&tm.app_handle, &committed, &tentative);
                }
            }
            Err(e) => debug!("Live preview decode stopped: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_millis(1000);

    #[test]
    fn no_preview_without_new_audio() {
        assert!(!due(0, Duration::from_secs(10), Duration::ZERO));
    }

    #[test]
    fn waits_at_least_the_minimum_interval() {
        assert!(!due(16_000, Duration::from_millis(699), Duration::ZERO));
        assert!(due(16_000, Duration::from_millis(700), Duration::ZERO));
    }

    #[test]
    fn waits_twice_a_slow_decode() {
        let slow = Duration::from_millis(400);
        assert!(!due(16_000, Duration::from_millis(799), slow));
        assert!(due(16_000, Duration::from_millis(800), slow));
        // A decode of 2 s waits 4 s, not the minimum.
        assert!(!due(16_000, S * 3, S * 2));
        assert!(due(16_000, S * 4, S * 2));
    }

    #[test]
    fn window_rolls_only_when_the_next_audio_would_overflow() {
        assert!(
            !overflows(0, WINDOW_SAMPLES * 2),
            "an empty window is never rolled"
        );
        assert!(!overflows(100, WINDOW_SAMPLES - 100));
        assert!(overflows(100, WINDOW_SAMPLES - 99));
    }

    #[test]
    fn a_pause_closes_a_window_that_has_audio() {
        assert!(!closes_window(0, S), "nothing to close");
        assert!(!closes_window(100, Duration::from_millis(399)));
        assert!(closes_window(100, Duration::from_millis(400)));
    }

    #[test]
    fn the_budget_scales_the_last_decode_to_the_window() {
        let s4 = 4 * 16_000;
        assert!(affordable(Duration::from_millis(700), s4, s4 * 2)); // 1.4 s
        assert!(!affordable(S, s4, s4 * 2)); // 2 s
        assert!(
            affordable(S * 2, s4, s4 / 4),
            "a short window is cheap again"
        );
        assert!(affordable(S * 9, 0, WINDOW_SAMPLES), "nothing measured yet");
    }

    #[test]
    fn a_slow_model_previews_short_phrases_and_skips_only_the_long_window() {
        // Qwen3-ASR 1.7B, about 4x real time: 250 ms per second of audio.
        let six = 6 * 16_000;
        let last = Duration::from_millis(1500);
        assert!(affordable(last, six, six), "the 6 s window it just did");
        assert!(
            !affordable(last, six, WINDOW_SAMPLES),
            "8 s would pass the limit"
        );
        assert!(
            affordable(last, six, 2 * 16_000),
            "after a pause, 2 s is fine"
        );
    }

    #[test]
    fn committed_text_joins_without_empty_gaps() {
        assert_eq!(join("", "oi"), "oi");
        assert_eq!(join("oi", ""), "oi");
        assert_eq!(join("oi", "tudo bem"), "oi tudo bem");
    }
}
