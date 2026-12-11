//! Per-source rate limit of the anonymous sign-in routes `/v1/auth/login` and
//! `/v1/auth/callback` (security review G2 on PR #246): each start writes a login-state row, so
//! one source must not be able to write thousands. The `governor` crate does the counting (GCRA);
//! this module only decides the key (the client address) and keeps the key table bounded.

use std::net::{IpAddr, Ipv4Addr};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderMap;
use governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};

/// Requests one source may send at once …
pub const BURST: u32 = 20;
/// … and then one more per this interval (20 per minute sustained).
pub const REPLENISH: Duration = Duration::from_secs(3);
/// Above this many tracked sources, sources back at full burst are forgotten.
const MAX_TRACKED: usize = 10_000;
/// Requests whose client address is unknown share this one key.
const UNKNOWN_SOURCE: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

/// The sign-in limiter of one api process.
#[derive(Clone)]
pub struct SignInThrottle {
    limiter: Arc<DefaultKeyedRateLimiter<IpAddr>>,
    trusted_proxy_hops: usize,
}

impl SignInThrottle {
    /// [`BURST`] / [`REPLENISH`] per source. `trusted_proxy_hops` = how many proxies we run in
    /// front of the api (0 locally; 1 behind the AWS ALB).
    pub fn new(trusted_proxy_hops: usize) -> Self {
        Self::with_quota(
            NonZeroU32::new(BURST).unwrap_or(NonZeroU32::MIN),
            REPLENISH,
            trusted_proxy_hops,
        )
    }

    pub fn with_quota(burst: NonZeroU32, replenish: Duration, trusted_proxy_hops: usize) -> Self {
        let quota = Quota::with_period(replenish)
            .unwrap_or_else(|| Quota::per_second(NonZeroU32::MIN))
            .allow_burst(burst);
        SignInThrottle {
            limiter: Arc::new(RateLimiter::keyed(quota)),
            trusted_proxy_hops,
        }
    }

    /// True when the request may go on (and counts it).
    pub fn allow(&self, peer: Option<IpAddr>, headers: &HeaderMap) -> bool {
        let source = client_ip(peer, headers, self.trusted_proxy_hops).unwrap_or(UNKNOWN_SOURCE);
        let allowed = self.limiter.check_key(&source).is_ok();
        if self.limiter.len() > MAX_TRACKED {
            self.limiter.retain_recent();
        }
        allowed
    }
}

/// The client address: the TCP peer with no proxy in front; behind `hops` proxies of ours (each
/// appends the address it saw to `X-Forwarded-For`), the `hops`-th entry from the right. Entries
/// further left are client-supplied and never trusted. `None` when it cannot be known.
pub fn client_ip(peer: Option<IpAddr>, headers: &HeaderMap, hops: usize) -> Option<IpAddr> {
    if hops == 0 {
        return peer;
    }
    let entries: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .collect();
    let index = entries.len().checked_sub(hops)?;
    entries.get(index)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(values: &[&str]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for value in values {
            map.append("x-forwarded-for", value.parse().unwrap());
        }
        map
    }

    const PEER: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9)));

    #[test]
    fn client_ip_trusts_only_our_own_hops() {
        // No proxy: the peer, whatever the header claims.
        assert_eq!(client_ip(PEER, &headers(&["203.0.113.7"]), 0), PEER);
        // One ALB: the right-most entry (the one the ALB appended); spoofed entries are left of it.
        assert_eq!(
            client_ip(PEER, &headers(&["198.51.100.1, 203.0.113.7"]), 1),
            Some("203.0.113.7".parse().unwrap())
        );
        assert_eq!(
            client_ip(PEER, &headers(&["198.51.100.1", "203.0.113.7"]), 1),
            Some("203.0.113.7".parse().unwrap())
        );
        assert_eq!(
            client_ip(PEER, &headers(&["198.51.100.1, 203.0.113.7"]), 2),
            Some("198.51.100.1".parse().unwrap())
        );
        // Fewer entries than hops, or garbage: unknown.
        assert_eq!(client_ip(PEER, &headers(&[]), 1), None);
        assert_eq!(client_ip(PEER, &headers(&["not-an-ip"]), 1), None);
    }

    #[test]
    fn each_source_has_its_own_budget() {
        let throttle =
            SignInThrottle::with_quota(NonZeroU32::new(2).unwrap(), Duration::from_secs(60), 0);
        let a = Some("203.0.113.1".parse().unwrap());
        let b = Some("203.0.113.2".parse().unwrap());
        let none = HeaderMap::new();
        assert!(throttle.allow(a, &none));
        assert!(throttle.allow(a, &none));
        assert!(
            !throttle.allow(a, &none),
            "third request in the burst window"
        );
        assert!(throttle.allow(b, &none), "another source is not affected");
    }
}
