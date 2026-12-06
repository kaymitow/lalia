//! Stop a recording after a long silence. The stream worker sees only the
//! frames the recorder's VAD passes as speech, so the time since its last
//! frame is the time since anyone last spoke.

use std::time::Duration;

/// Whether a recording that has had no speech for `since_speech` should stop.
/// A zero `limit` is off.
pub(super) fn should_stop(limit: Duration, since_speech: Duration) -> bool {
    !limit.is_zero() && since_speech >= limit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_when_the_limit_is_zero() {
        assert!(!should_stop(Duration::ZERO, Duration::from_secs(10_000)));
    }

    #[test]
    fn stops_once_the_silence_reaches_the_limit() {
        let limit = Duration::from_secs(30);
        assert!(!should_stop(limit, Duration::from_secs(29)));
        assert!(should_stop(limit, Duration::from_secs(30)));
        assert!(should_stop(limit, Duration::from_secs(120)));
    }
}
