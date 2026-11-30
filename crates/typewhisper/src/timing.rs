//! One line in the log per dictation with how long its steps took, as the
//! macOS app logs its latency, so that a slow dictation can be told apart
//! from a slow engine in a bug report. Numbers only: never the text, its
//! language or the app it went to.

use std::time::Duration;

use serde_json::Value;

/// The numbers of one dictation, from the moment its recording stopped.
#[derive(Debug, Default)]
pub struct DictationTiming {
    /// The recording's length, as the engine counted it.
    pub audio_ms: Option<u64>,
    /// How long the dictation waited for its model to load again.
    pub model_wait: Option<Duration>,
    /// How long the engine took for the text.
    pub decode_ms: Option<u64>,
    /// From the stop to the text.
    pub to_text: Option<Duration>,
}

impl DictationTiming {
    /// Takes the recording's length and the engine's time from a
    /// transcription's result.
    pub fn engine(&mut self, result: &Value) {
        self.audio_ms = result["audioMs"].as_u64();
        self.decode_ms = result["decodeMs"].as_u64();
    }

    /// The line for a dictation that ended `total` after its recording
    /// stopped; `-` for a step it did not take.
    pub fn line(&self, total: Duration) -> String {
        let number = |value: Option<u64>| value.map_or("-".to_owned(), |value| value.to_string());
        let ms = |value: Option<Duration>| number(value.map(|value| value.as_millis() as u64));
        format!(
            "dictation timing: audio={} model_wait={} decode={} stop_to_text={} stop_to_end={}",
            number(self.audio_ms),
            ms(self.model_wait),
            number(self.decode_ms),
            ms(self.to_text),
            total.as_millis(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_line_has_numbers_and_dashes_for_missing_steps() {
        let mut timing = DictationTiming::default();
        assert_eq!(
            timing.line(Duration::from_millis(250)),
            "dictation timing: audio=- model_wait=- decode=- stop_to_text=- stop_to_end=250"
        );
        timing.engine(&json!({"text": "secret", "audioMs": 14400, "decodeMs": 301}));
        timing.model_wait = Some(Duration::from_millis(12));
        timing.to_text = Some(Duration::from_micros(612_900));
        assert_eq!(
            timing.line(Duration::from_millis(700)),
            "dictation timing: audio=14400 model_wait=12 decode=301 stop_to_text=612 stop_to_end=700"
        );
    }
}
