//! The grant cache of ONE request (card T-0156).
//!
//! Before T-0156 every permission check read the caller's grants again (a 4-table join), so a
//! screen that checks 3–10 permissions paid 3–10 identical reads. Inside [`scope`] the first
//! check of [`crate::RoleAccess`] reads ALL of the caller's grants once (the same statement
//! without the code filter) and the later checks of the same request filter that list in memory.
//!
//! Why it cannot leak and why a role change still applies on the next request:
//! - The cache is a tokio task-local that [`scope`] creates EMPTY around one request (the api
//!   wraps every handler in it) and drops when the request's future ends. Nothing is stored in
//!   the shared state, the session or across requests, so the next request reads the grants
//!   fresh (T-0040 AC-S5 stays true per request).
//! - It holds the grants of ONE principal and answers only for exactly that principal (tenant +
//!   user + membership, `Principal: Eq`). A check for any other principal — another tenant or
//!   another user, which a request never does — reads the database as before and is not cached.
//! - The grants were read inside the principal's own tenant transaction (RLS: this tenant only),
//!   as before.
//! - Every function of this crate that writes roles, grants or assignments [`clear`]s it, so a
//!   request that changes roles and then checks again reads the new state.
//! - Outside a scope (the worker, tests, seeds) nothing is cached: the behaviour before T-0156.

use std::cell::RefCell;
use std::future::Future;
use std::sync::Arc;

use crate::{DataScope, Principal};

/// (permission code, effective scope) of every grant the principal holds.
pub(crate) type Held = Arc<Vec<(String, DataScope)>>;

struct Entry {
    principal: Principal,
    held: Held,
}

tokio::task_local! {
    static CACHE: RefCell<Option<Entry>>;
}

/// Runs `request` with an empty grant cache that ends with it.
pub async fn scope<F: Future>(request: F) -> F::Output {
    CACHE.scope(RefCell::new(None), request).await
}

/// Whether the current task runs inside [`scope`].
pub(crate) fn active() -> bool {
    CACHE.try_with(|_| ()).is_ok()
}

/// The cached grants of exactly `principal`, if read already in this request.
pub(crate) fn lookup(principal: &Principal) -> Option<Held> {
    CACHE
        .try_with(|cache| {
            cache
                .borrow()
                .as_ref()
                .filter(|entry| entry.principal == *principal)
                .map(|entry| Arc::clone(&entry.held))
        })
        .ok()
        .flatten()
}

/// Remembers `held` for `principal` when the cache of this request is still empty.
pub(crate) fn store(principal: &Principal, held: &Held) {
    let _ = CACHE.try_with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.is_none() {
            *cache = Some(Entry {
                principal: *principal,
                held: Arc::clone(held),
            });
        }
    });
}

/// Forgets the cached grants of this request (after a write of roles, grants or assignments).
pub fn clear() {
    let _ = CACHE.try_with(|cache| {
        cache.borrow_mut().take();
    });
}

#[cfg(test)]
mod tests {
    use kernel::{TenantContext, TenantId, UserId};
    use uuid::Uuid;

    use super::*;

    fn principal(n: u128) -> Principal {
        Principal {
            tenant: TenantContext {
                tenant_id: TenantId::from_uuid(Uuid::from_u128(n)),
            },
            user_id: UserId::from_uuid(Uuid::from_u128(n + 100)),
            membership_id: Uuid::from_u128(n + 200),
        }
    }

    fn held() -> Held {
        Arc::new(vec![("a.b.c".to_owned(), DataScope::All)])
    }

    #[tokio::test]
    async fn nothing_is_cached_outside_a_request() {
        assert!(!active());
        store(&principal(1), &held());
        assert!(lookup(&principal(1)).is_none());
    }

    #[tokio::test]
    async fn the_cache_answers_only_for_its_principal_and_ends_with_the_request() {
        scope(async {
            assert!(active());
            assert!(lookup(&principal(1)).is_none());
            store(&principal(1), &held());
            assert_eq!(lookup(&principal(1)), Some(held()));
            // Another tenant / user / membership is never answered from the cache.
            assert!(lookup(&principal(2)).is_none());
            let mut other_membership = principal(1);
            other_membership.membership_id = Uuid::from_u128(999);
            assert!(lookup(&other_membership).is_none());
            // A second principal does not replace the first.
            store(&principal(2), &held());
            assert!(lookup(&principal(2)).is_none());
            clear();
            assert!(lookup(&principal(1)).is_none());
        })
        .await;
        // The next request starts empty.
        scope(async {
            assert!(lookup(&principal(1)).is_none());
        })
        .await;
    }
}
