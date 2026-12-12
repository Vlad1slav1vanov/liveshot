#[cfg(any(windows, target_os = "macos"))]
use std::time::{Duration, Instant};

#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Status {
    pub id: u64,
    pub is_gif: bool,
    pub stage: Stage,
    pub timer: Option<String>,
    pub audio: Option<crate::settings::AudioSources>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    #[cfg(any(windows, target_os = "macos"))]
    Countdown(u8),
    #[default]
    Starting,
    Capturing,
    Finishing {
        exit_requested: bool,
    },
}

impl Stage {
    pub fn started(&mut self) {
        if *self == Self::Starting {
            *self = Self::Capturing;
        }
    }

    pub fn stop(&mut self, quit: bool) -> bool {
        if let Self::Finishing { exit_requested } = self {
            *exit_requested |= quit;
            return false;
        }
        *self = Self::Finishing {
            exit_requested: quit,
        };
        true
    }

    pub fn exit_requested(&self) -> bool {
        matches!(
            self,
            Self::Finishing {
                exit_requested: true
            }
        )
    }
}

/// Deadlines stay anchored to the user's confirmation and the first frame.
/// A blocked event loop skips ticks instead of shifting the timer.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) struct Clock {
    pub stage: Stage,
    origin: Instant,
    timer: bool,
}

#[cfg(any(windows, target_os = "macos"))]
impl Clock {
    pub fn new(now: Instant, delay: u8, timer: bool) -> Self {
        Self {
            stage: if delay == 0 {
                Stage::Starting
            } else {
                Stage::Countdown(delay)
            },
            origin: now + Duration::from_secs(delay.into()),
            timer,
        }
    }

    pub fn first_frame(&mut self, at: Instant) {
        if self.stage == Stage::Starting {
            self.origin = at;
            self.stage.started();
        }
    }

    pub fn advance(&mut self, now: Instant) -> Option<Instant> {
        match self.stage {
            Stage::Countdown(_) if now >= self.origin => {
                self.stage = Stage::Starting;
                None
            }
            Stage::Countdown(_) => {
                let left = self.origin.duration_since(now);
                let seconds = left.as_secs() + u64::from(left.subsec_nanos() != 0);
                self.stage = Stage::Countdown(seconds as u8);
                Some(self.origin - Duration::from_secs(seconds - 1))
            }
            Stage::Capturing if self.timer => {
                Some(self.origin + Duration::from_secs(self.elapsed(now) + 1))
            }
            _ => None,
        }
    }

    fn elapsed(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.origin).as_secs()
    }

    pub fn time(&self, now: Instant) -> Option<String> {
        (self.timer && self.stage == Stage::Capturing).then(|| {
            let elapsed = self.elapsed(now);
            let minutes = (elapsed / 60) % 60;
            let seconds = elapsed % 60;
            if elapsed >= 3600 {
                format!("{:02}:{minutes:02}:{seconds:02}", elapsed / 3600)
            } else {
                format!("{minutes:02}:{seconds:02}")
            }
        })
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn countdown_is_cancellable_until_its_deadline() {
        let start = Instant::now();
        for delay in [0, 3, 5] {
            let mut clock = Clock::new(start, delay, true);
            for second in 0..delay {
                let now = start + Duration::from_secs(second.into());
                assert_eq!(clock.advance(now), Some(now + Duration::from_secs(1)));
                assert_eq!(clock.stage, Stage::Countdown(delay - second));
                assert_eq!(clock.time(now), None);
            }
            assert_eq!(
                clock.advance(start + Duration::from_secs(delay.into())),
                None
            );
            assert_eq!(clock.stage, Stage::Starting);
        }
    }

    #[test]
    fn late_ticks_catch_up_and_timer_begins_at_first_frame() {
        let start = Instant::now();
        let mut clock = Clock::new(start, 5, true);
        assert_eq!(
            clock.advance(start + Duration::from_millis(3300)),
            Some(start + Duration::from_secs(4))
        );
        assert_eq!(clock.stage, Stage::Countdown(2));
        clock.advance(start + Duration::from_secs(5));
        let first = start + Duration::from_secs(7);
        clock.first_frame(first);
        for (elapsed, label) in [(0, "00:00"), (65, "01:05"), (3600, "01:00:00")] {
            let at = first + Duration::from_secs(elapsed);
            assert_eq!(clock.time(at).as_deref(), Some(label));
            assert_eq!(
                clock.advance(at + Duration::from_millis(975)),
                Some(at + Duration::from_secs(1))
            );
        }
        clock.stage.stop(false);
        clock.first_frame(first);
        assert_eq!(clock.time(first), None);
        assert_eq!(clock.advance(first), None);
        let mut hidden = Clock::new(start, 0, false);
        hidden.first_frame(first);
        assert_eq!(hidden.time(first), None);
        assert_eq!(hidden.advance(first), None);
    }
}
