//! Layer 1 `identity` (architecture/module-boundaries.md): who the caller is.
//!
//! ADR-0017: Keycloak authenticates (passwords, MFA, lockout, reset live there — no credential
//! code here); this crate is the BFF side (D2): the only OIDC client of the web app
//! (authorization code + PKCE S256, confidential). The OIDC protocol work (authorize URL, code
//! exchange, PKCE, JWKS, ID-token signature and claim checks) is the `openidconnect` crate
//! ([`keycloak`], [`id_token`]); this crate owns OUR sessions (`__Host-`
//! cookie, SHA-256-hashed 256-bit token, one tenant per session, idle + absolute timeouts from the
//! tenant settings, absolute counted from `auth_time`), the CSRF token + Origin rule, company
//! switch, step-up / re-auth (`acr`, `max_age`, `prompt=login`) and logout.
//!
//! Public interface: [`Identity::authenticate`] (`current_user()` of module-boundaries.md) and the
//! login round trip ([`Identity::start`], [`Identity::callback`]). Every database access goes
//! through the T-0091 SECURITY DEFINER doors ([`store`]).
//!
//! Card T-0093 is delivered in parts: part 1 = login, session, switch, step-up, re-auth, logout,
//! CSRF/Origin. Part 2 = back-channel logout endpoint + event-feed worker job. Part 3 = invites
//! (send, list, resend, revoke, accept through the accept door) + the Keycloak provisioning client
//! ([`keycloak::Keycloak::invitee`], [`keycloak::Keycloak::send_actions_email`]); membership
//! deactivate lives with the memberships in the `access` crate (`access::users`).

pub mod config;
pub mod crypto;
pub mod id_token;
pub mod keycloak;
pub mod service;
pub mod store;
#[cfg(feature = "test-util")]
pub mod testing;

pub use config::{ClientCredentials, ClientKinds, ConfigProblem, IdentityConfig, Secret};
pub use service::{
    CallbackInput, CurrentSession, INVITE_ACCEPT, INVITE_CREATE, INVITE_LIFETIME, INVITE_RESEND,
    INVITE_REVOKE, Identity, InviteCreateInput, InviteKind, InvitePage, InviteStanding,
    InviteStart, InviteState, InviteView, LoginStart, MAX_INVITE_ROLES, MembershipKind,
    MembershipView, Outcome, PREHIRE_INVITE, Purpose, RequestInfo, SessionView, SignedIn,
    invite_standings_in, normalized_email,
};

/// The session cookie (AC-S3: `__Host-` prefix, `Secure; HttpOnly; SameSite=Lax; Path=/`, no
/// `Domain`).
pub const SESSION_COOKIE: &str = "__Host-datropix_session";
/// The pre-session cookie that binds a login state to this browser (ADR-0016 D6.2).
pub const PRE_SESSION_COOKIE: &str = "__Host-datropix_login";
/// Set when a logout could not end the Keycloak session: the next authorize uses `prompt=login`
/// (ADR-0017 D2.10). Holds no secret.
pub const FORCE_LOGIN_COOKIE: &str = "__Host-datropix_relogin";
/// The request header carrying the CSRF token.
pub const CSRF_HEADER: &str = "x-csrf-token";
