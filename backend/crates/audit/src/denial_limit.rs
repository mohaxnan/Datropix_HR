//! [`DenialLimiter`]: keeps a flood of refused changes from flooding the audit log (T-0107).
//!
//! Per (tenant, actor) and fixed window (default 10 minutes), the refusals are counted and a row
//! is written only at the 1st, 10th, 100th, 1000th... refusal of the window, carrying the count so
//! far. N refusals in a window cost at most `1 + log10(N)` rows. The first row of the next window
//! also carries the refusals of the previous window that no row reported yet.
//!
//! The counter lives in the process (no table: `audit_events` is append-only and a counter table
//! would need a migration). Consequences, accepted for now: a restart forgets the counts, and each
//! API instance limits on its own (rows per window ≤ instances × (1 + log10 N)). A DB-backed
//! counter is a follow-up if that is not enough.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use uuid::Uuid;

/// Default window of the process-wide limiter.
pub const DENIAL_WINDOW: Duration = Duration::from_secs(600);
/// At most this many (tenant, actor) keys are tracked; expired ones are pruned first.
const MAX_KEYS: usize = 10_000;

/// What to do with one refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    /// Write a row. `attempts`: refusals of this actor in the current window, this one included.
    /// `unreported_before`: refusals of the PREVIOUS window that no row counted.
    Record {
        attempts: u64,
        unreported_before: u64,
    },
    /// Counted, no row.
    Suppress,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    window_start: Instant,
    attempts: u64,
    reported: u64,
}

/// Counts refusals per (tenant, actor) in fixed windows.
#[derive(Debug)]
pub struct DenialLimiter {
    window: Duration,
    entries: Mutex<HashMap<(Uuid, Uuid), Entry>>,
}

static GLOBAL: LazyLock<DenialLimiter> = LazyLock::new(|| DenialLimiter::new(DENIAL_WINDOW));

impl DenialLimiter {
    pub fn new(window: Duration) -> Self {
        DenialLimiter {
            window,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// The process-wide limiter used by [`crate::AccessChangeLog::new`].
    pub fn global() -> &'static DenialLimiter {
        &GLOBAL
    }

    /// Counts one refusal of `actor` in `tenant` now.
    pub fn admit(&self, tenant: Uuid, actor: Uuid) -> Admit {
        self.admit_at(tenant, actor, Instant::now())
    }

    /// [`Self::admit`] at a given instant (tests).
    pub fn admit_at(&self, tenant: Uuid, actor: Uuid, now: Instant) -> Admit {
        // A poisoned lock only means another thread panicked mid-update of a counter: keep counting.
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (tenant, actor);
        if let Some(entry) = entries.get_mut(&key) {
            if now.saturating_duration_since(entry.window_start) < self.window {
                entry.attempts = entry.attempts.saturating_add(1);
                if is_milestone(entry.attempts) {
                    entry.reported = entry.attempts;
                    return Admit::Record {
                        attempts: entry.attempts,
                        unreported_before: 0,
                    };
                }
                return Admit::Suppress;
            }
            let unreported_before = entry.attempts - entry.reported;
            *entry = Entry {
                window_start: now,
                attempts: 1,
                reported: 1,
            };
            return Admit::Record {
                attempts: 1,
                unreported_before,
            };
        }
        if entries.len() >= MAX_KEYS {
            let window = self.window;
            entries.retain(|_, entry| now.saturating_duration_since(entry.window_start) < window);
        }
        // Still full: record without tracking (more rows, never a lost refusal).
        if entries.len() < MAX_KEYS {
            entries.insert(
                key,
                Entry {
                    window_start: now,
                    attempts: 1,
                    reported: 1,
                },
            );
        }
        Admit::Record {
            attempts: 1,
            unreported_before: 0,
        }
    }
}

/// 1, 10, 100, 1000, ...
fn is_milestone(mut n: u64) -> bool {
    if n == 0 {
        return false;
    }
    while n.is_multiple_of(10) {
        n /= 10;
    }
    n == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn milestones() {
        let hits: Vec<u64> = (0..=1000).filter(|n| is_milestone(*n)).collect();
        assert_eq!(hits, [1, 10, 100, 1000]);
    }

    #[test]
    fn repeated_refusals_collapse_into_counted_rows() {
        let limiter = DenialLimiter::new(Duration::from_secs(60));
        let (tenant, actor) = (Uuid::now_v7(), Uuid::now_v7());
        let start = Instant::now();
        let recorded: Vec<Admit> = (0..150)
            .map(|_| limiter.admit_at(tenant, actor, start))
            .filter(|admit| *admit != Admit::Suppress)
            .collect();
        assert_eq!(
            recorded,
            [1, 10, 100].map(|attempts| Admit::Record {
                attempts,
                unreported_before: 0
            })
        );

        // Another actor, another tenant: own counters.
        let other = Uuid::now_v7();
        assert_eq!(
            limiter.admit_at(tenant, other, start),
            Admit::Record {
                attempts: 1,
                unreported_before: 0
            }
        );
        assert_eq!(
            limiter.admit_at(other, actor, start),
            Admit::Record {
                attempts: 1,
                unreported_before: 0
            }
        );

        // Next window: a row again, carrying the 50 refusals no row counted (101..=150).
        let later = start + Duration::from_secs(60);
        assert_eq!(
            limiter.admit_at(tenant, actor, later),
            Admit::Record {
                attempts: 1,
                unreported_before: 50
            }
        );
        assert_eq!(limiter.admit_at(tenant, actor, later), Admit::Suppress);
    }

    #[test]
    fn a_full_table_prunes_expired_keys_and_never_drops_a_refusal() {
        let limiter = DenialLimiter::new(Duration::from_secs(60));
        let tenant = Uuid::now_v7();
        let start = Instant::now();
        for _ in 0..MAX_KEYS {
            limiter.admit_at(tenant, Uuid::now_v7(), start);
        }
        // Full and nothing expired: still recorded (untracked).
        let late = Uuid::now_v7();
        assert!(matches!(
            limiter.admit_at(tenant, late, start),
            Admit::Record { attempts: 1, .. }
        ));
        // After the window the old keys are pruned and new ones tracked again.
        let later = start + Duration::from_secs(61);
        assert!(matches!(
            limiter.admit_at(tenant, late, later),
            Admit::Record { attempts: 1, .. }
        ));
        assert_eq!(limiter.admit_at(tenant, late, later), Admit::Suppress);
        assert_eq!(
            limiter
                .entries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
            1
        );
    }
}
