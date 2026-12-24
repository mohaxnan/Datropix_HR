//! The identity SECURITY DEFINER doors of migration 0012 (T-0091 reduced by ADR-0017: D7 doors, the
//! A2.5 tests that stay — (g) via catalog.rs/SYSTEM_FUNCTIONS.md, (h) (i) (l) (m→KC-6 DB part) (n) (p)
//! (r) (s) (w) — and KC-6 (a)/(b) on the DB side). Every door is called through the real `app_user`
//! / `app_worker` login roles; the owner pool only arranges state (expire a row, suspend a tenant)
//! and is the independent "second connection" oracle.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use chrono::{DateTime, Duration, Utc};
use common::{insert_membership, insert_tenant, insert_user, owner_tx};
use db::testing::TestDb;
use db::{DbError, roles};
use sqlx::PgPool;
use uuid::Uuid;

const ISS: &str = "https://auth.example.test/realms/datropix";
const OTHER_ISS: &str = "https://auth.example.test/realms/datropix-platform";

fn sqlstate(error: sqlx::Error) -> String {
    DbError::from(error).sqlstate().unwrap_or_default()
}

/// A fresh 32-byte value standing in for a SHA-256 output.
fn secret() -> Vec<u8> {
    let mut bytes = Uuid::now_v7().as_bytes().to_vec();
    bytes.extend_from_slice(Uuid::now_v7().as_bytes());
    bytes
}

type SessionRow = (Uuid, Uuid, DateTime<Utc>, DateTime<Utc>);

struct World {
    db: TestDb,
    user_pool: PgPool,
    worker_pool: PgPool,
    tenant_a: Uuid,
    tenant_b: Uuid,
    /// Member of A and B with the non-privileged role `employee`, linked to (ISS, "sub-member").
    user: Uuid,
}

async fn link(pool: &PgPool, user: Uuid, subject: &str) {
    sqlx::query("UPDATE users SET kc_issuer = $2, kc_subject = $3 WHERE id = $1")
        .bind(user)
        .bind(ISS)
        .bind(subject)
        .execute(pool)
        .await
        .unwrap();
}

async fn world() -> World {
    let db = TestDb::create().await;
    let pool = db.migrator();
    let tenant_a = insert_tenant(pool, "a").await;
    let tenant_b = insert_tenant(pool, "b").await;
    let user = insert_user(pool, "member@example.test").await;
    link(pool, user, "sub-member").await;
    insert_membership(pool, tenant_a, user, &["employee"]).await;
    insert_membership(pool, tenant_b, user, &["employee"]).await;
    let user_pool = db.raw_pool_as(roles::USER).await;
    let worker_pool = db.raw_pool_as(roles::WORKER).await;
    World {
        db,
        user_pool,
        worker_pool,
        tenant_a,
        tenant_b,
        user,
    }
}

struct Login<'a> {
    subject: &'a str,
    tenant: Uuid,
    auth_age: Duration,
    mfa: bool,
    sid: Option<&'a str>,
    replace: Option<&'a [u8]>,
}

impl World {
    async fn finish(self) {
        self.user_pool.close().await;
        self.worker_pool.close().await;
        self.db.drop_database().await;
    }

    fn owner(&self) -> &PgPool {
        self.db.migrator()
    }

    fn login<'a>(&self, subject: &'a str, tenant: Uuid) -> Login<'a> {
        Login {
            subject,
            tenant,
            auth_age: Duration::seconds(5),
            mfa: false,
            sid: Some("kc-sid-1"),
            replace: None,
        }
    }

    async fn create(&self, login: &Login<'_>) -> Option<(Vec<u8>, SessionRow)> {
        let token = secret();
        let row: Option<SessionRow> = sqlx::query_as(
            "SELECT * FROM auth_create_session($1, $2, $3, $4, $5, $6, $7, NULL, NULL, $8)",
        )
        .bind(ISS)
        .bind(login.subject)
        .bind(login.tenant)
        .bind(&token)
        .bind(Utc::now() - login.auth_age)
        .bind(login.mfa)
        .bind(login.sid)
        .bind(login.replace)
        .fetch_optional(&self.user_pool)
        .await
        .unwrap();
        row.map(|r| (token, r))
    }

    /// A session of the shared member in `tenant` (no MFA needed there).
    async fn session(&self, tenant: Uuid) -> Vec<u8> {
        self.create(&self.login("sub-member", tenant))
            .await
            .expect("login")
            .0
    }

    async fn resolves(&self, token: &[u8]) -> bool {
        sqlx::query("SELECT * FROM auth_resolve_session($1)")
            .bind(token)
            .fetch_optional(&self.user_pool)
            .await
            .unwrap()
            .is_some()
    }

    async fn set_role(&self, tenant: Uuid, user: Uuid, role: &str) {
        let mut tx = owner_tx(self.owner(), tenant).await;
        sqlx::query(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Role')
             ON CONFLICT (tenant_id, code) DO NOTHING",
        )
        .bind(tenant)
        .bind(role)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code)
             SELECT tenant_id, id, $3 FROM user_memberships WHERE tenant_id = $1 AND user_id = $2",
        )
        .bind(tenant)
        .bind(user)
        .bind(role)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn invite(&self, tenant: Uuid, email: &str, roles: &[&str]) -> Vec<u8> {
        let token = secret();
        let mut tx = owner_tx(self.owner(), tenant).await;
        sqlx::query(
            "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at)
             VALUES ($1, $2, $3, $4, clock_timestamp() + interval '47 hours')",
        )
        .bind(tenant)
        .bind(email)
        .bind(roles)
        .bind(&token)
        .execute(&mut *tx)
        .await
        .unwrap();
        for role in roles {
            sqlx::query(
                "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Role')
                 ON CONFLICT (tenant_id, code) DO NOTHING",
            )
            .bind(tenant)
            .bind(*role)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        token
    }

    async fn accept(&self, token: &[u8], subject: &str, email: &str) -> Option<(Uuid, Uuid, Uuid)> {
        sqlx::query_as("SELECT * FROM auth_invite_accept($1, $2, $3, $4)")
            .bind(token)
            .bind(ISS)
            .bind(subject)
            .bind(email)
            .fetch_optional(&self.user_pool)
            .await
            .unwrap()
    }

    async fn apply_event(
        &self,
        at: DateTime<Utc>,
        id: &str,
        subject: Option<&str>,
        revoke: bool,
        mfa: Option<bool>,
    ) -> (bool, i32) {
        sqlx::query_as("SELECT * FROM auth_idp_event_apply($1, 'user_events', $2, $3, $4, $5, $6)")
            .bind(ISS)
            .bind(at)
            .bind(id)
            .bind(subject)
            .bind(revoke)
            .bind(mfa)
            .fetch_one(&self.worker_pool)
            .await
            .unwrap()
    }
}

// Login state ------------------------------------------------------------------------------------

async fn put_state(pool: &PgPool, state: &[u8], binding: &[u8], flow: &str, invite: Option<&[u8]>) {
    sqlx::query("SELECT auth_login_state_put($1, $2, $3, $4, $5, $6)")
        .bind(state)
        .bind(binding)
        .bind("synthetic-nonce-0123456789abcdef")
        .bind("synthetic-pkce-verifier-0123456789-abcdefghijklmnop")
        .bind(flow)
        .bind(invite)
        .execute(pool)
        .await
        .unwrap();
}

type StateRow = (String, String, String, Option<Vec<u8>>, DateTime<Utc>);

async fn take_state(pool: &PgPool, state: &[u8], binding: &[u8]) -> Option<StateRow> {
    sqlx::query_as("SELECT * FROM auth_login_state_take($1, $2)")
        .bind(state)
        .bind(binding)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn login_state_is_single_use_bound_to_the_browser_and_expires_in_10_minutes() {
    let w = world().await;
    let (state, binding) = (secret(), secret());
    put_state(&w.user_pool, &state, &binding, "login", None).await;
    let ttl: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM expires_at - created_at)::float8 FROM auth_login_states",
    )
    .fetch_one(w.owner())
    .await
    .unwrap();
    assert!((599.0..=600.0).contains(&ttl), "TTL {ttl}");
    let row = take_state(&w.user_pool, &state, &binding)
        .await
        .expect("first use");
    assert_eq!(row.2, "login");
    assert_eq!(row.3, None);
    assert_eq!(
        take_state(&w.user_pool, &state, &binding).await,
        None,
        "second use"
    );

    // Wrong browser: nothing, AND the row is gone (deleted on use, success or failure).
    let state = secret();
    put_state(&w.user_pool, &state, &binding, "login", None).await;
    assert_eq!(take_state(&w.user_pool, &state, &secret()).await, None);
    assert_eq!(take_state(&w.user_pool, &state, &binding).await, None);

    // Expired: nothing (A2.5 (i): same answer as unknown / used / wrong binding).
    let state = secret();
    put_state(&w.user_pool, &state, &binding, "reauth", None).await;
    sqlx::query(
        "UPDATE auth_login_states SET created_at = created_at - interval '11 minutes',
                                      expires_at = expires_at - interval '11 minutes'",
    )
    .execute(w.owner())
    .await
    .unwrap();
    assert_eq!(take_state(&w.user_pool, &state, &binding).await, None);
    assert_eq!(take_state(&w.user_pool, &secret(), &binding).await, None);

    // The invite flow carries the invite token hash across the round trip.
    let (state, invite) = (secret(), secret());
    put_state(
        &w.user_pool,
        &state,
        &binding,
        "invite_accept",
        Some(&invite),
    )
    .await;
    let row = take_state(&w.user_pool, &state, &binding).await.unwrap();
    assert_eq!(row.3, Some(invite));
    w.finish().await;
}

#[tokio::test]
async fn login_state_under_concurrency_is_taken_exactly_once() {
    // A2.5 (h) for the login state.
    let w = world().await;
    for _ in 0..5 {
        let (state, binding) = (secret(), secret());
        put_state(&w.user_pool, &state, &binding, "login", None).await;
        let (p1, p2) = (w.user_pool.clone(), w.user_pool.clone());
        let (s1, b1, s2, b2) = (state.clone(), binding.clone(), state, binding);
        let (r1, r2) = tokio::join!(
            tokio::spawn(async move { take_state(&p1, &s1, &b1).await }),
            tokio::spawn(async move { take_state(&p2, &s2, &b2).await }),
        );
        let wins = [r1.unwrap(), r2.unwrap()]
            .iter()
            .filter(|r| r.is_some())
            .count();
        assert_eq!(wins, 1);
    }
    w.finish().await;
}

// Users + sessions ------------------------------------------------------------------------------

#[tokio::test]
async fn find_user_by_subject_returns_only_the_linked_user() {
    let w = world().await;
    let row: Option<(Uuid, String, bool, String)> =
        sqlx::query_as("SELECT * FROM auth_find_user_by_subject($1, $2)")
            .bind(ISS)
            .bind("sub-member")
            .fetch_optional(&w.user_pool)
            .await
            .unwrap();
    assert_eq!(
        row,
        Some((
            w.user,
            "member@example.test".to_owned(),
            false,
            "active".to_owned()
        ))
    );
    for (issuer, subject) in [
        (OTHER_ISS, "sub-member"),
        (ISS, "sub-unknown"),
        (ISS, "SUB-MEMBER"),
    ] {
        let none: Option<(Uuid, String, bool, String)> =
            sqlx::query_as("SELECT * FROM auth_find_user_by_subject($1, $2)")
                .bind(issuer)
                .bind(subject)
                .fetch_optional(&w.user_pool)
                .await
                .unwrap();
        assert_eq!(none, None, "{issuer} {subject}");
    }
    w.finish().await;
}

#[tokio::test]
async fn create_session_counts_from_auth_time_and_stores_sid_and_mfa() {
    let w = world().await;
    let (token, (session, user, expires, idle)) =
        w.create(&w.login("sub-member", w.tenant_a)).await.unwrap();
    assert_eq!(user, w.user);
    let stored: (Vec<u8>, bool, Option<String>, DateTime<Utc>, i32) = sqlx::query_as(
        "SELECT token_hash, mfa_verified, kc_sid, authenticated_at, idle_timeout_s FROM sessions WHERE id = $1",
    )
    .bind(session)
    .fetch_one(w.owner())
    .await
    .unwrap();
    assert_eq!(
        stored.0, token,
        "only the hash the caller computed is stored"
    );
    assert!(!stored.1);
    assert_eq!(stored.2.as_deref(), Some("kc-sid-1"));
    // Default absolute 12 h from auth_time, idle 30 min.
    assert_eq!((expires - stored.3).num_seconds(), 43_200);
    assert!(
        idle <= Utc::now() + Duration::minutes(30) && idle > Utc::now() + Duration::minutes(29)
    );
    assert!(w.resolves(&token).await);

    // D2.8: an auth_time whose remaining absolute time is under 5 min opens nothing; 10 min left is fine.
    let mut old = w.login("sub-member", w.tenant_a);
    old.auth_age = Duration::hours(12) - Duration::minutes(4);
    assert!(w.create(&old).await.is_none(), "< 5 min left");
    old.auth_age = Duration::hours(12) - Duration::minutes(10);
    let (_, (_, _, expires, idle)) = w.create(&old).await.unwrap();
    assert!(idle <= expires, "idle never past the absolute expiry");
    // An auth_time far in the future is refused (skew > 5 min).
    let mut future = w.login("sub-member", w.tenant_a);
    future.auth_age = Duration::minutes(-10);
    assert!(w.create(&future).await.is_none());
    w.finish().await;
}

#[tokio::test]
async fn create_session_refuses_every_wrong_state_alike() {
    // A2.5 (l) and (i): each refusal is the same "no row".
    let w = world().await;
    let pool = w.owner();
    let outsider = insert_tenant(pool, "outsider").await;
    let suspended = insert_tenant(pool, "suspended").await;
    insert_membership(pool, suspended, w.user, &["employee"]).await;
    sqlx::query("UPDATE tenants SET status = 'suspended' WHERE id = $1")
        .bind(suspended)
        .execute(pool)
        .await
        .unwrap();
    let disabled = insert_user(pool, "disabled@example.test").await;
    link(pool, disabled, "sub-disabled").await;
    insert_membership(pool, w.tenant_a, disabled, &["employee"]).await;
    sqlx::query("UPDATE users SET status = 'disabled' WHERE id = $1")
        .bind(disabled)
        .execute(pool)
        .await
        .unwrap();
    let unlinked = insert_user(pool, "unlinked@example.test").await;
    insert_membership(pool, w.tenant_a, unlinked, &["employee"]).await;

    for (label, login) in [
        ("no membership", w.login("sub-member", outsider)),
        ("suspended tenant", w.login("sub-member", suspended)),
        ("disabled user", w.login("sub-disabled", w.tenant_a)),
        ("unknown subject", w.login("sub-nobody", w.tenant_a)),
    ] {
        assert!(w.create(&login).await.is_none(), "{label}");
    }
    // Wrong issuer: the same subject in another realm is another person.
    let row: Option<SessionRow> = sqlx::query_as(
        "SELECT * FROM auth_create_session($1, 'sub-member', $2, $3, clock_timestamp(), true, NULL, NULL, NULL, NULL)",
    )
    .bind(OTHER_ISS)
    .bind(w.tenant_a)
    .bind(secret())
    .fetch_optional(&w.user_pool)
    .await
    .unwrap();
    assert!(row.is_none(), "other issuer");

    // A suspended membership.
    let mut tx = owner_tx(pool, w.tenant_b).await;
    sqlx::query("UPDATE user_memberships SET status = 'suspended' WHERE user_id = $1")
        .bind(w.user)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(
        w.create(&w.login("sub-member", w.tenant_b)).await.is_none(),
        "suspended membership"
    );
    w.finish().await;
}

#[tokio::test]
async fn the_mfa_rule_needs_a_checked_acr_for_privileged_roles_tenant_policy_and_the_mirror() {
    // KC-2 / KC-2b on the DB side: mfa_verified comes from the checked acr; the door refuses without it.
    let w = world().await;
    // 1. privileged role in A.
    w.set_role(w.tenant_a, w.user, "owner").await;
    assert!(
        w.create(&w.login("sub-member", w.tenant_a)).await.is_none(),
        "owner without MFA"
    );
    let mut with_mfa = w.login("sub-member", w.tenant_a);
    with_mfa.mfa = true;
    assert!(w.create(&with_mfa).await.is_some(), "owner with MFA");
    // B still works without MFA.
    let b_token = w.session(w.tenant_b).await;
    // 2. tenant policy: B now requires MFA → the live non-MFA session in B stops resolving too.
    sqlx::query("UPDATE tenants SET mfa_required = true WHERE id = $1")
        .bind(w.tenant_b)
        .execute(w.owner())
        .await
        .unwrap();
    assert!(
        !w.resolves(&b_token).await,
        "policy change applies to live sessions"
    );
    assert!(w.create(&w.login("sub-member", w.tenant_b)).await.is_none());
    sqlx::query("UPDATE tenants SET mfa_required = false WHERE id = $1")
        .bind(w.tenant_b)
        .execute(w.owner())
        .await
        .unwrap();
    // 3. the mirror (user has OTP in Keycloak): required everywhere for this user.
    w.apply_event(
        Utc::now(),
        "e-otp-on",
        Some("sub-member"),
        false,
        Some(true),
    )
    .await;
    assert!(
        w.create(&w.login("sub-member", w.tenant_b)).await.is_none(),
        "mirror true"
    );
    let listed: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT tenant_id, mfa_required FROM auth_list_memberships($1) ORDER BY tenant_name_en",
    )
    .bind(w.user)
    .fetch_all(&w.user_pool)
    .await
    .unwrap();
    assert_eq!(listed, vec![(w.tenant_a, true), (w.tenant_b, true)]);
    w.finish().await;
}

#[tokio::test]
async fn replace_token_rotates_only_a_session_of_the_same_user() {
    let w = world().await;
    let mine = w.session(w.tenant_a).await;
    let other_user = insert_user(w.owner(), "other@example.test").await;
    link(w.owner(), other_user, "sub-other").await;
    insert_membership(w.owner(), w.tenant_a, other_user, &["employee"]).await;
    let theirs = w.create(&w.login("sub-other", w.tenant_a)).await.unwrap().0;

    let mut rotate = w.login("sub-member", w.tenant_a);
    rotate.replace = Some(&theirs);
    w.create(&rotate).await.unwrap();
    assert!(
        w.resolves(&theirs).await,
        "another user's session is untouched"
    );
    rotate.replace = Some(&mine);
    let (new, _) = w.create(&rotate).await.unwrap();
    assert!(!w.resolves(&mine).await && w.resolves(&new).await);
    w.finish().await;
}

#[tokio::test]
async fn switch_session_never_extends_a_login_and_applies_the_mfa_rule_to_the_target() {
    // A2.5 (r).
    let w = world().await;
    let mut login = w.login("sub-member", w.tenant_a);
    login.auth_age = Duration::hours(2);
    let (old, (_, _, old_expires, _)) = w.create(&login).await.unwrap();
    let switch = "SELECT * FROM auth_switch_session($1, $2, $3, NULL, $4)";
    let new = secret();
    let row: Option<(Uuid, Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(switch)
        .bind(&old)
        .bind(w.tenant_b)
        .bind(&new)
        .bind(3600) // target bound 1 h < 2 h already used → nothing left
        .fetch_optional(&w.user_pool)
        .await
        .unwrap();
    assert!(
        row.is_none(),
        "the target's absolute bound counts from authenticated_at"
    );
    let row: (Uuid, Uuid, DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(switch)
        .bind(&old)
        .bind(w.tenant_b)
        .bind(&new)
        .bind(Option::<i32>::None)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(row.1, w.tenant_b);
    assert!(row.2 <= old_expires, "never later than the old session");
    assert!(!w.resolves(&old).await && w.resolves(&new).await);
    let sid: Option<String> =
        sqlx::query_scalar("SELECT kc_sid FROM sessions WHERE token_hash = $1")
            .bind(&new)
            .fetch_one(w.owner())
            .await
            .unwrap();
    assert_eq!(
        sid.as_deref(),
        Some("kc-sid-1"),
        "the Keycloak sid is carried over"
    );

    // Revoked old session; then a target that needs MFA from a non-MFA session; then no membership.
    let refused: Option<(Uuid, Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(switch)
        .bind(&old)
        .bind(w.tenant_a)
        .bind(secret())
        .bind(Option::<i32>::None)
        .fetch_optional(&w.user_pool)
        .await
        .unwrap();
    assert!(refused.is_none(), "revoked old session");
    w.set_role(w.tenant_a, w.user, "hr_admin").await;
    let refused: Option<(Uuid, Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(switch)
        .bind(&new)
        .bind(w.tenant_a)
        .bind(secret())
        .bind(Option::<i32>::None)
        .fetch_optional(&w.user_pool)
        .await
        .unwrap();
    assert!(refused.is_none(), "target needs MFA");
    let outsider = insert_tenant(w.owner(), "outsider").await;
    let refused: Option<(Uuid, Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(switch)
        .bind(&new)
        .bind(outsider)
        .bind(secret())
        .bind(Option::<i32>::None)
        .fetch_optional(&w.user_pool)
        .await
        .unwrap();
    assert!(refused.is_none(), "no membership in the target");
    assert!(w.resolves(&new).await, "a refused switch revokes nothing");
    w.finish().await;
}

#[tokio::test]
async fn idle_timeout_and_touch() {
    // A2.5 (s).
    let w = world().await;
    let token = w.session(w.tenant_a).await;
    let touch = "SELECT * FROM auth_session_touch($1)";
    // A fresh session: the touch is a no-op (< 60 s since last_seen_at).
    let before: DateTime<Utc> =
        sqlx::query_scalar("SELECT idle_expires_at FROM sessions WHERE token_hash = $1")
            .bind(&token)
            .fetch_one(w.owner())
            .await
            .unwrap();
    let same: DateTime<Utc> = sqlx::query_scalar(touch)
        .bind(&token)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(same, before);
    // 10 min idle: the touch extends to now + 30 min (written once).
    sqlx::query(
        "UPDATE sessions SET last_seen_at = last_seen_at - interval '10 minutes',
                             idle_expires_at = idle_expires_at - interval '10 minutes' WHERE token_hash = $1",
    )
    .bind(&token)
    .execute(w.owner())
    .await
    .unwrap();
    let extended: DateTime<Utc> = sqlx::query_scalar(touch)
        .bind(&token)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert!(extended > before);
    // Never past expires_at.
    sqlx::query(
        "UPDATE sessions SET last_seen_at = clock_timestamp() - interval '2 minutes',
                             expires_at = clock_timestamp() + interval '5 minutes',
                             idle_expires_at = clock_timestamp() + interval '1 minute' WHERE token_hash = $1",
    )
    .bind(&token)
    .execute(w.owner())
    .await
    .unwrap();
    let touched: DateTime<Utc> = sqlx::query_scalar(touch)
        .bind(&token)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    let (idle, expires): (DateTime<Utc>, DateTime<Utc>) =
        sqlx::query_as("SELECT idle_expires_at, expires_at FROM sessions WHERE token_hash = $1")
            .bind(&token)
            .fetch_one(w.owner())
            .await
            .unwrap();
    assert_eq!(touched, idle);
    assert_eq!(idle, expires, "capped at the absolute expiry");
    // Idle-expired: does not resolve, and a touch cannot revive it.
    sqlx::query(
        "UPDATE sessions SET last_seen_at = clock_timestamp() - interval '40 minutes',
                             idle_expires_at = clock_timestamp() - interval '1 second' WHERE token_hash = $1",
    )
    .bind(&token)
    .execute(w.owner())
    .await
    .unwrap();
    assert!(!w.resolves(&token).await);
    let revived: Option<DateTime<Utc>> = sqlx::query_scalar(touch)
        .bind(&token)
        .fetch_optional(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(revived, None);
    w.finish().await;
}

// Revocation (KC-6, DB side) --------------------------------------------------------------------

#[tokio::test]
async fn one_call_revokes_a_users_sessions_in_every_tenant() {
    // A2.5 (m) → KC-6: a two-tenant user.
    let w = world().await;
    let (a, b, keep) = (
        w.session(w.tenant_a).await,
        w.session(w.tenant_b).await,
        w.session(w.tenant_a).await,
    );
    let count: i32 = sqlx::query_scalar("SELECT auth_revoke_user_sessions($1, $2)")
        .bind(w.user)
        .bind(&keep)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    assert!(!w.resolves(&a).await && !w.resolves(&b).await && w.resolves(&keep).await);
    sqlx::query("SELECT auth_revoke_session($1)")
        .bind(&keep)
        .execute(&w.user_pool)
        .await
        .unwrap();
    assert!(!w.resolves(&keep).await, "logout");
    w.finish().await;
}

#[tokio::test]
async fn backchannel_logout_revokes_by_sid_for_that_issuer_only_and_jti_is_single_use() {
    let w = world().await;
    let a = w.session(w.tenant_a).await;
    let b = w.session(w.tenant_b).await;
    let mut other_sid = w.login("sub-member", w.tenant_a);
    other_sid.sid = Some("kc-sid-2");
    let other = w.create(&other_sid).await.unwrap().0;

    let by_sid = "SELECT auth_revoke_sessions_by_kc_sid($1, $2)";
    let wrong_issuer: i32 = sqlx::query_scalar(by_sid)
        .bind(OTHER_ISS)
        .bind("kc-sid-1")
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(wrong_issuer, 0);
    let revoked: i32 = sqlx::query_scalar(by_sid)
        .bind(ISS)
        .bind("kc-sid-1")
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(revoked, 2, "the sid's sessions in every tenant");
    assert!(!w.resolves(&a).await && !w.resolves(&b).await && w.resolves(&other).await);

    // jti: first use true, replay false, also under concurrency (A2.5 (h) style).
    let jti_use = "SELECT auth_backchannel_jti_use($1, clock_timestamp() + interval '2 minutes')";
    let jti = secret();
    let first: bool = sqlx::query_scalar(jti_use)
        .bind(&jti)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    let replay: bool = sqlx::query_scalar(jti_use)
        .bind(&jti)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert!(first && !replay);
    for _ in 0..5 {
        let jti = secret();
        let (p1, p2, j1, j2) = (w.user_pool.clone(), w.user_pool.clone(), jti.clone(), jti);
        let (r1, r2) = tokio::join!(
            tokio::spawn(async move {
                sqlx::query_scalar::<_, bool>(jti_use)
                    .bind(j1)
                    .fetch_one(&p1)
                    .await
                    .unwrap()
            }),
            tokio::spawn(async move {
                sqlx::query_scalar::<_, bool>(jti_use)
                    .bind(j2)
                    .fetch_one(&p2)
                    .await
                    .unwrap()
            }),
        );
        assert_eq!(u8::from(r1.unwrap()) + u8::from(r2.unwrap()), 1);
    }
    // The kept window is clamped to 1..60 min whatever the caller says.
    let jti = secret();
    sqlx::query("SELECT auth_backchannel_jti_use($1, clock_timestamp() + interval '1 day')")
        .bind(&jti)
        .execute(&w.user_pool)
        .await
        .unwrap();
    let kept: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM expires_at - created_at)::float8 FROM auth_backchannel_jti WHERE jti_hash = $1",
    )
    .bind(&jti)
    .fetch_one(w.owner())
    .await
    .unwrap();
    assert!(kept <= 3600.0, "{kept}");
    // Once the kept window is over, the same jti is a first use again (the token itself has expired).
    sqlx::query(
        "UPDATE auth_backchannel_jti SET created_at = created_at - interval '2 hours',
                                         expires_at = expires_at - interval '2 hours' WHERE jti_hash = $1",
    )
    .bind(&jti)
    .execute(w.owner())
    .await
    .unwrap();
    let again: bool = sqlx::query_scalar(jti_use)
        .bind(&jti)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert!(again);
    w.finish().await;
}

#[tokio::test]
async fn event_feed_revokes_everywhere_sets_the_mirror_and_never_replays_an_old_event() {
    // KC-6 (b) DB side: with no Keycloak session at all, a feed event revokes in every tenant.
    let w = world().await;
    let (a, b) = (w.session(w.tenant_a).await, w.session(w.tenant_b).await);
    let t0 = Utc::now() - Duration::minutes(1);
    assert_eq!(
        w.apply_event(t0, "e1", Some("sub-member"), true, Some(true))
            .await,
        (true, 2)
    );
    assert!(!w.resolves(&a).await && !w.resolves(&b).await);
    let mirror: bool = sqlx::query_scalar("SELECT mfa_enabled FROM users WHERE id = $1")
        .bind(w.user)
        .fetch_one(w.owner())
        .await
        .unwrap();
    assert!(mirror);

    // A re-poll of the same or an older event changes nothing (it must not revoke the new login).
    let mut fresh = w.login("sub-member", w.tenant_a);
    fresh.mfa = true;
    let new = w.create(&fresh).await.unwrap().0;
    assert_eq!(
        w.apply_event(t0, "e1", Some("sub-member"), true, None)
            .await,
        (false, 0)
    );
    assert_eq!(
        w.apply_event(
            t0 - Duration::seconds(1),
            "e0",
            Some("sub-member"),
            true,
            Some(false)
        )
        .await,
        (false, 0)
    );
    assert!(w.resolves(&new).await);
    // Unknown subject: only the mark moves.
    assert_eq!(
        w.apply_event(
            t0 + Duration::seconds(1),
            "e2",
            Some("sub-nobody"),
            true,
            None
        )
        .await,
        (true, 0)
    );
    // Heartbeat: polled_at only.
    let heartbeat: (bool, i32) = sqlx::query_as(
        "SELECT * FROM auth_idp_event_apply($1, 'admin_events', NULL, NULL, NULL, NULL, NULL)",
    )
    .bind(ISS)
    .fetch_one(&w.worker_pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, (false, 0));
    type MarkRow = (String, Option<DateTime<Utc>>, Option<String>, DateTime<Utc>);
    let marks: Vec<MarkRow> = sqlx::query_as("SELECT * FROM auth_idp_event_mark($1)")
        .bind(ISS)
        .fetch_all(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].0, "admin_events");
    assert_eq!(marks[0].1, None);
    assert_eq!(marks[1].2.as_deref(), Some("e2"));

    // The API role cannot drive the feed.
    let error = sqlx::query(
        "SELECT * FROM auth_idp_event_apply($1, 'user_events', now(), 'x', NULL, true, NULL)",
    )
    .bind(ISS)
    .execute(&w.user_pool)
    .await
    .unwrap_err();
    assert_eq!(sqlstate(error), "42501");
    w.finish().await;
}

#[tokio::test]
async fn event_feed_applies_every_event_of_one_millisecond_once_in_any_id_order() {
    // claude-qa F2 (PR #226): Keycloak event ids are random; two events with the SAME time must both
    // be applied whatever their id order, and a re-poll of either must not apply it again.
    let w = world().await;
    let t = Utc::now() - Duration::minutes(1);
    for (first, second) in [("e-b", "e-a"), ("e-c", "e-d")] {
        let at = if first == "e-b" {
            t
        } else {
            t + Duration::seconds(1)
        };
        // A higher id first, then a lower one (and the reverse in the second round).
        let mut login = w.login("sub-member", w.tenant_a);
        login.mfa = true;
        let s1 = w.create(&login).await.unwrap().0;
        let (applied, revoked) = w
            .apply_event(at, first, Some("sub-member"), true, None)
            .await;
        assert!(applied && revoked >= 1, "{first}");
        assert!(!w.resolves(&s1).await);
        let s2 = w.create(&login).await.unwrap().0;
        assert_eq!(
            w.apply_event(at, second, Some("sub-member"), true, None)
                .await,
            (true, 1),
            "{second} at the same time must not be skipped"
        );
        assert!(!w.resolves(&s2).await, "the revoke of {second} was lost");

        // Re-poll of the same millisecond: both already applied, a newer login survives.
        let s3 = w.create(&login).await.unwrap().0;
        for id in [first, second] {
            assert_eq!(
                w.apply_event(at, id, Some("sub-member"), true, None).await,
                (false, 0),
                "{id} applied twice"
            );
        }
        assert!(w.resolves(&s3).await);
    }
    // An event older than the mark is skipped even with an unseen id.
    assert_eq!(
        w.apply_event(t, "e-z", Some("sub-member"), true, None)
            .await,
        (false, 0)
    );
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT unnest(ids_at_mark) FROM auth_idp_event_marks WHERE issuer = $1 AND feed = 'user_events' ORDER BY 1",
    )
    .bind(ISS)
    .fetch_all(w.owner())
    .await
    .unwrap();
    assert_eq!(ids, ["e-c", "e-d"], "the set resets when the mark moves on");
    w.finish().await;
}

// Invites ---------------------------------------------------------------------------------------

#[tokio::test]
async fn invite_lookup_shows_one_open_invite_and_nothing_about_the_inviter() {
    let w = world().await;
    let token = w
        .invite(w.tenant_a, "new.person@example.test", &["employee"])
        .await;
    let row: (
        Uuid,
        Uuid,
        String,
        String,
        String,
        Vec<String>,
        DateTime<Utc>,
    ) = sqlx::query_as("SELECT * FROM auth_invite_lookup($1)")
        .bind(&token)
        .fetch_one(&w.user_pool)
        .await
        .unwrap();
    assert_eq!(row.1, w.tenant_a);
    assert_eq!(row.4, "new.person@example.test");
    assert_eq!(row.5, ["employee"]);
    // Revoked and unknown give the same nothing (A2.5 (i)).
    let mut tx = owner_tx(w.owner(), w.tenant_a).await;
    sqlx::query("UPDATE user_invites SET revoked_at = now() WHERE token_hash = $1")
        .bind(&token)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for hash in [token, secret()] {
        let none: Vec<(Uuid,)> = sqlx::query_as("SELECT invite_id FROM auth_invite_lookup($1)")
            .bind(&hash)
            .fetch_all(&w.user_pool)
            .await
            .unwrap();
        assert!(none.is_empty());
    }
    w.finish().await;
}

#[tokio::test]
async fn invite_accept_creates_the_user_with_a_db_id_and_is_single_use() {
    // A2.5 (w), (h), AC-I6.
    let w = world().await;
    let token = w
        .invite(
            w.tenant_a,
            "new.person@example.test",
            &["employee", "manager"],
        )
        .await;
    let (user, tenant, membership) = w
        .accept(&token, "sub-new", "  New.Person@Example.TEST ")
        .await
        .expect("accepted");
    assert_eq!(tenant, w.tenant_a);
    let stored: (String, Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT email, kc_issuer, kc_subject, password_hash FROM users WHERE id = $1",
    )
    .bind(user)
    .fetch_one(w.owner())
    .await
    .unwrap();
    assert_eq!(
        stored,
        (
            "new.person@example.test".to_owned(),
            Some(ISS.to_owned()),
            Some("sub-new".to_owned()),
            None
        )
    );
    let listed: Vec<(Uuid, Vec<String>)> =
        sqlx::query_as("SELECT tenant_id, role_codes FROM auth_list_memberships($1)")
            .bind(user)
            .fetch_all(&w.user_pool)
            .await
            .unwrap();
    assert_eq!(
        listed,
        vec![(
            w.tenant_a,
            vec!["employee".to_owned(), "manager".to_owned()]
        )]
    );
    let _ = membership;
    // Second use: nothing.
    assert_eq!(
        w.accept(&token, "sub-new", "new.person@example.test").await,
        None
    );

    // Two parallel accepts of one invite (two different accounts, same verified e-mail): exactly one.
    for i in 0..3 {
        let email = format!("race-{i}@example.test");
        let token = w.invite(w.tenant_a, &email, &["employee"]).await;
        let (p1, p2) = (w.user_pool.clone(), w.user_pool.clone());
        let call = |pool: PgPool, token: Vec<u8>, subject: String, email: String| async move {
            sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
                "SELECT * FROM auth_invite_accept($1, $2, $3, $4)",
            )
            .bind(token)
            .bind(ISS)
            .bind(subject)
            .bind(email)
            .fetch_optional(&pool)
            .await
            .unwrap()
        };
        let (r1, r2) = tokio::join!(
            tokio::spawn(call(
                p1,
                token.clone(),
                format!("sub-race-{i}-a"),
                email.clone()
            )),
            tokio::spawn(call(p2, token, format!("sub-race-{i}-b"), email)),
        );
        let wins = [r1.unwrap(), r2.unwrap()]
            .iter()
            .filter(|r| r.is_some())
            .count();
        assert_eq!(wins, 1);
    }
    w.finish().await;
}

#[tokio::test]
async fn invite_accept_links_an_existing_person_once_and_refuses_every_mismatch() {
    // A2.5 (n), AC-I3: the existing person's own login; never a credential change.
    let w = world().await;
    let pool = w.owner();
    let third = insert_tenant(pool, "third").await;

    // Existing, already linked person joins a new tenant.
    let token = w.invite(third, "member@example.test", &["employee"]).await;
    assert_eq!(
        w.accept(&token, "sub-intruder", "member@example.test")
            .await,
        None,
        "another account"
    );
    let (user, _, _) = w
        .accept(&token, "sub-member", "member@example.test")
        .await
        .unwrap();
    assert_eq!(user, w.user);

    // The same e-mail can never be taken over by a second Keycloak account: a linked row refuses.
    let token = w.invite(third, "member@example.test", &["employee"]).await;
    assert_eq!(
        w.accept(&token, "sub-member-2", "member@example.test")
            .await,
        None,
        "linked row, other account"
    );

    // E-mail mismatch; invite e-mail differs from the linked user's e-mail; already a member;
    // role code unknown in the tenant; expired; suspended tenant.
    let token = w
        .invite(w.tenant_a, "someone@example.test", &["employee"])
        .await;
    assert_eq!(
        w.accept(&token, "sub-someone", "other@example.test").await,
        None,
        "e-mail mismatch"
    );
    let token = w.invite(third, "alias@example.test", &["employee"]).await;
    assert_eq!(
        w.accept(&token, "sub-member", "alias@example.test").await,
        None,
        "linked user, other e-mail"
    );
    let token = w
        .invite(w.tenant_a, "member@example.test", &["employee"])
        .await;
    assert_eq!(
        w.accept(&token, "sub-member", "member@example.test").await,
        None,
        "already a member"
    );
    // A role code the tenant does not have (the invite row itself cannot check it: array, no FK).
    // And an expired invite (the close-only trigger protects expires_at, so it is written in the past).
    let (ghost, late) = (secret(), secret());
    let mut tx = owner_tx(pool, w.tenant_a).await;
    sqlx::query(
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at)
         VALUES ($1, 'norole@example.test', ARRAY['ghost_role'], $2, clock_timestamp() + interval '1 hour')",
    )
    .bind(w.tenant_a)
    .bind(&ghost)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, created_at, expires_at)
         VALUES ($1, 'late@example.test', ARRAY['employee'], $2, now() - interval '3 days', now() - interval '1 day')",
    )
    .bind(w.tenant_a)
    .bind(&late)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        w.accept(&ghost, "sub-norole", "norole@example.test").await,
        None,
        "unknown role"
    );
    assert_eq!(
        w.accept(&late, "sub-late", "late@example.test").await,
        None,
        "expired"
    );
    let token = w
        .invite(third, "suspended@example.test", &["employee"])
        .await;
    sqlx::query("UPDATE tenants SET status = 'suspended' WHERE id = $1")
        .bind(third)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        w.accept(&token, "sub-susp", "suspended@example.test").await,
        None,
        "suspended tenant"
    );

    // Nothing above created a user for a refused accept.
    let refused_users: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM users WHERE kc_subject IN ('sub-intruder', 'sub-member-2', 'sub-someone', 'sub-norole', 'sub-late', 'sub-susp')",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(refused_users, 0);
    w.finish().await;
}

#[tokio::test]
async fn invite_accept_never_links_by_email_so_an_invite_cannot_open_another_tenant() {
    // Security B2 (PR #226), ADR-0017 D4.1 + D4.7: a users row without a Keycloak link (legacy or
    // platform-created) is NEVER linked by an invite's e-mail. Victim: unlinked, active member of A.
    // Tenant B invites the victim's e-mail and a NEW Keycloak account accepts it.
    let w = world().await;
    let pool = w.owner();
    let victim = insert_user(pool, "victim@example.test").await;
    insert_membership(pool, w.tenant_a, victim, &["employee"]).await;
    let token = w
        .invite(w.tenant_b, "victim@example.test", &["employee"])
        .await;

    // Same generic refusal as every other mismatch (no row, no RAISE).
    assert_eq!(
        w.accept(&token, "sub-new-account", "victim@example.test")
            .await,
        None,
        "an unlinked row must not be linked by e-mail"
    );

    // Nothing changed: the victim stays unlinked, no user for the new account, no membership in B,
    // and the invite is still open (the platform door T-0099 decides, not the tenant).
    let (issuer, subject): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT kc_issuer, kc_subject FROM users WHERE id = $1")
            .bind(victim)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!((issuer, subject), (None, None), "victim got linked");
    let new_account: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE kc_subject = 'sub-new-account'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(new_account, 0);
    let mut tx = owner_tx(pool, w.tenant_b).await;
    let in_b: i64 = sqlx::query_scalar("SELECT count(*) FROM user_memberships WHERE user_id = $1")
        .bind(victim)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let open: bool =
        sqlx::query_scalar("SELECT accepted_at IS NULL FROM user_invites WHERE token_hash = $1")
            .bind(&token)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(in_b, 0, "membership in B created");
    assert!(open, "a refused accept closed the invite");

    // The new account opens no session: not in A (the victim's tenant, never named by the invite),
    // not in B (the inviting tenant).
    for tenant in [w.tenant_a, w.tenant_b] {
        assert!(
            w.create(&w.login("sub-new-account", tenant))
                .await
                .is_none(),
            "an invite of B opened a session in {tenant}"
        );
    }
    assert_eq!(
        w.accept(&token, "sub-new-account", "victim@example.test")
            .await,
        None,
        "a retry must not change the answer"
    );
    w.finish().await;
}

// Events + purge --------------------------------------------------------------------------------

#[tokio::test]
async fn security_events_keep_only_a_source_prefix_and_purge_removes_expired_rows_only() {
    // AC-A6 + A2.5 (p).
    let w = world().await;
    for (pool, source) in [
        (&w.user_pool, "203.0.113.77"),
        (&w.worker_pool, "2001:db8:1:2:3:4:5:6"),
    ] {
        sqlx::query(
            "SELECT auth_security_event_record('login_refused', NULL, $1::inet, gen_random_uuid())",
        )
        .bind(source)
        .execute(pool)
        .await
        .unwrap();
    }
    let prefixes: Vec<String> =
        sqlx::query_scalar("SELECT source_prefix::text FROM auth_security_events ORDER BY 1")
            .fetch_all(w.owner())
            .await
            .unwrap();
    assert_eq!(prefixes, ["2001:db8:1:2::/64", "203.0.113.0/24"]);

    // Arrange: one live + one expired row of each kind, one old event.
    let binding = secret();
    put_state(&w.user_pool, &secret(), &binding, "login", None).await;
    put_state(&w.user_pool, &secret(), &binding, "login", None).await;
    sqlx::query("SELECT auth_backchannel_jti_use($1, NULL)")
        .bind(secret())
        .execute(&w.user_pool)
        .await
        .unwrap();
    sqlx::query("SELECT auth_backchannel_jti_use($1, NULL)")
        .bind(secret())
        .execute(&w.user_pool)
        .await
        .unwrap();
    for sql in [
        "UPDATE auth_login_states SET created_at = created_at - interval '1 hour', expires_at = expires_at - interval '1 hour'
         WHERE id = (SELECT id FROM auth_login_states ORDER BY id LIMIT 1)",
        "UPDATE auth_backchannel_jti SET created_at = created_at - interval '1 hour', expires_at = expires_at - interval '1 hour'
         WHERE jti_hash = (SELECT jti_hash FROM auth_backchannel_jti ORDER BY jti_hash LIMIT 1)",
        "UPDATE auth_security_events SET occurred_at = occurred_at - interval '91 days'
         WHERE id = (SELECT id FROM auth_security_events ORDER BY id LIMIT 1)",
    ] {
        sqlx::query(sql).execute(w.owner()).await.unwrap();
    }
    let counts: (i64, i64, i64) = sqlx::query_as("SELECT * FROM auth_purge_expired()")
        .fetch_one(&w.worker_pool)
        .await
        .unwrap();
    assert_eq!(counts, (1, 1, 1));
    let left: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM auth_login_states), (SELECT count(*) FROM auth_backchannel_jti),
                (SELECT count(*) FROM auth_security_events)",
    )
    .fetch_one(w.owner())
    .await
    .unwrap();
    assert_eq!(left, (1, 1, 1));
    // The API role cannot purge.
    let error = sqlx::query("SELECT * FROM auth_purge_expired()")
        .execute(&w.user_pool)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42501");
    w.finish().await;
}

/// T-0245 (migration 0075): the session's client kind is what `auth_create_session` was given,
/// `auth_resolve_session` answers it, a company switch keeps it, a caller without the argument gets
/// WEB, and nothing but WEB / MOBILE_APP is stored.
#[tokio::test]
async fn a_session_keeps_the_client_kind_it_was_created_with() {
    let w = world().await;
    let create = "SELECT * FROM auth_create_session($1, 'sub-member', $2, $3, clock_timestamp(), false, 'kc-sid-k', NULL, NULL, NULL, $4)";
    let kind_of = |token: Vec<u8>| {
        let pool = w.user_pool.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT client_kind FROM auth_resolve_session($1)")
                .bind(token)
                .fetch_optional(&pool)
                .await
                .unwrap()
        }
    };

    let app = secret();
    let row: Option<SessionRow> = sqlx::query_as(create)
        .bind(ISS)
        .bind(w.tenant_a)
        .bind(&app)
        .bind("MOBILE_APP")
        .fetch_optional(&w.user_pool)
        .await
        .unwrap();
    assert!(row.is_some());
    assert_eq!(kind_of(app.clone()).await.as_deref(), Some("MOBILE_APP"));

    // A company switch never changes the client.
    let switched = secret();
    let row: Option<SessionRow> =
        sqlx::query_as("SELECT * FROM auth_switch_session($1, $2, $3, NULL, NULL)")
            .bind(&app)
            .bind(w.tenant_b)
            .bind(&switched)
            .fetch_optional(&w.user_pool)
            .await
            .unwrap();
    assert!(row.is_some());
    assert_eq!(kind_of(switched).await.as_deref(), Some("MOBILE_APP"));

    // The 10-argument call (the binary before 0075) still opens a session, as WEB.
    let old_caller = secret();
    let row: Option<SessionRow> = sqlx::query_as(
        "SELECT * FROM auth_create_session($1, 'sub-member', $2, $3, clock_timestamp(), false, NULL, NULL, NULL, NULL)",
    )
    .bind(ISS)
    .bind(w.tenant_a)
    .bind(&old_caller)
    .fetch_optional(&w.user_pool)
    .await
    .unwrap();
    assert!(row.is_some());
    assert_eq!(kind_of(old_caller).await.as_deref(), Some("WEB"));

    // Anything else is refused by the CHECK / NOT NULL, and no row is written.
    for (kind, state) in [
        (Some("TABLET"), "23514"),
        (Some("web"), "23514"),
        (None, "23502"),
    ] {
        let token = secret();
        let error = sqlx::query(create)
            .bind(ISS)
            .bind(w.tenant_a)
            .bind(&token)
            .bind(kind)
            .execute(&w.user_pool)
            .await
            .unwrap_err();
        assert_eq!(sqlstate(error), state, "{kind:?}");
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE token_hash = $1")
            .bind(&token)
            .fetch_one(w.owner())
            .await
            .unwrap();
        assert_eq!(rows, 0, "{kind:?}: no session row");
    }

    // Runtime roles still cannot write the column directly (no grant on the global table).
    let error = sqlx::query("UPDATE sessions SET client_kind = 'MOBILE_APP'")
        .execute(&w.user_pool)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42501");
    w.finish().await;
}
