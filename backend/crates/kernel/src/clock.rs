//! The only source of "now". Code never calls `Utc::now()` directly, so tests can control time.

use chrono::{DateTime, Utc};

pub trait Clock: Send + Sync + 'static {
    /// The current instant, in UTC.
    fn now(&self) -> DateTime<Utc>;
}

/// The real wall clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

#[cfg(feature = "test-util")]
pub use fake::FakeClock;

#[cfg(feature = "test-util")]
mod fake {
    use std::sync::Mutex;

    use chrono::{DateTime, TimeDelta, Utc};

    use super::Clock;

    /// A clock that only moves when the test tells it to. Test builds only (`test-util` feature).
    #[derive(Debug)]
    pub struct FakeClock {
        now: Mutex<DateTime<Utc>>,
    }

    impl FakeClock {
        pub fn new(start: DateTime<Utc>) -> Self {
            FakeClock {
                now: Mutex::new(start),
            }
        }

        pub fn set(&self, instant: DateTime<Utc>) {
            *self.lock() = instant;
        }

        pub fn advance(&self, by: TimeDelta) {
            let mut now = self.lock();
            *now += by;
        }

        fn lock(&self) -> std::sync::MutexGuard<'_, DateTime<Utc>> {
            // A poisoned lock only means another test thread panicked; the value is still valid.
            self.now
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> DateTime<Utc> {
            *self.lock()
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeDelta, TimeZone};

    use super::*;

    #[test]
    fn fake_clock_moves_only_when_told() {
        let start = Utc.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap();
        let clock = FakeClock::new(start);
        assert_eq!(clock.now(), start);
        clock.advance(TimeDelta::minutes(90));
        assert_eq!(
            clock.now(),
            Utc.with_ymd_and_hms(2026, 12, 7, 10, 30, 0).unwrap()
        );
        clock.set(start);
        assert_eq!(clock.now(), start);
    }

    #[test]
    fn clock_is_usable_as_trait_object() {
        let clock: std::sync::Arc<dyn Clock> = std::sync::Arc::new(SystemClock);
        assert!(clock.now() > Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap());
    }
}
