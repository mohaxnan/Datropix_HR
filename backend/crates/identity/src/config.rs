//! Identity configuration: where Keycloak is, who we are to it, which browser origin we serve.
//!
//! Plain values: the api reads them from the environment (`bins/api/src/config.rs`). Every outbound
//! URL is derived from [`IdentityConfig::issuer`] only (ADR-0017 D2.1 allow-list, AC-I5): nothing
//! is ever taken from a request or from a Keycloak response (no discovery document is fetched).

use std::collections::BTreeMap;
use std::fmt;

use kernel::ClientKind;
use url::Url;

/// A secret value (client secret). `Debug` never prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Secret(value.into())
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// One confidential Keycloak client (client id + secret, `client_secret_basic`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientCredentials {
    pub client_id: String,
    pub client_secret: Secret,
}

/// Which kind of client each OIDC client id is (T-0245). A sign-in whose ID token was checked
/// against a client id that is not listed here opens no session (fail closed, never a default).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientKinds(BTreeMap<String, ClientKind>);

impl ClientKinds {
    /// Only `web_client_id`, as [`ClientKind::Web`]: the deployment today (one browser client). A
    /// phone-app client id is added when the Phase 5 app's OIDC client exists.
    pub fn web_only(web_client_id: &str) -> Self {
        ClientKinds(BTreeMap::from([(
            web_client_id.to_owned(),
            ClientKind::Web,
        )]))
    }

    /// Any mapping (tests and the future app client).
    pub fn new(entries: impl IntoIterator<Item = (String, ClientKind)>) -> Self {
        ClientKinds(entries.into_iter().collect())
    }

    /// The kind of `client_id` (exact match), `None` when it is not configured.
    pub fn kind_of(&self, client_id: &str) -> Option<ClientKind> {
        self.0.get(client_id).copied()
    }
}

/// The web route of an invite link (the SPA's accept page).
pub const INVITE_ACCEPT_PATH: &str = "/invite/accept";

/// The realm client named in an invite's actions e-mail (`execute-actions-email` `client_id`): a
/// client with every flow off whose one redirect URI is `{web origin}/invite/accept*`. The login
/// client keeps exact redirect URIs only (ADR-0017 D2.1), so it cannot carry the per-invite query.
pub const DEFAULT_INVITE_CLIENT_ID: &str = "datropix-invite";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityConfig {
    /// The realm issuer exactly as the ID token's `iss`, e.g. `https://auth.example/realms/datropix`.
    pub issuer: Url,
    /// The login client (ADR-0017 D2.1: confidential, code + PKCE, no service account).
    pub login_client: ClientCredentials,
    /// The provisioning client (D4.6): deletes a Keycloak user session at logout (D2.10); for an
    /// invite finds or creates the account and sends its actions e-mail (D4.5).
    pub provisioning_client: ClientCredentials,
    /// The one exact redirect URI registered on the login client: the web callback route (D2.5).
    pub redirect_uri: Url,
    /// The web app's origin (`scheme://host[:port]`). Every state-changing request that carries
    /// our cookies must send exactly this `Origin` (AC-C1–C3).
    pub web_origin: String,
    /// OIDC client id → the kind of client its sessions are (T-0245); stored with each session.
    pub client_kinds: ClientKinds,
    /// The client named in invite e-mails ([`DEFAULT_INVITE_CLIENT_ID`] unless configured); never
    /// the login client.
    pub invite_client_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConfigProblem {
    #[error("the issuer must be an http(s) URL with a path /realms/<realm> and nothing else")]
    Issuer,
    #[error("the redirect URI must be an absolute http(s) URL without a fragment")]
    RedirectUri,
    #[error("the web origin must be scheme://host[:port] with no path")]
    WebOrigin,
    #[error("https is required outside loopback addresses")]
    InsecureTransport,
    #[error(
        "the invite client id must be set and must not be the login or the provisioning client id"
    )]
    InviteClient,
}

impl IdentityConfig {
    /// Checks the shapes the rest of the crate relies on.
    pub fn validate(&self) -> Result<(), ConfigProblem> {
        if realm_parts(&self.issuer).is_none() {
            return Err(ConfigProblem::Issuer);
        }
        let redirect_ok = matches!(self.redirect_uri.scheme(), "http" | "https")
            && self.redirect_uri.fragment().is_none()
            && self.redirect_uri.host_str().is_some();
        if !redirect_ok {
            return Err(ConfigProblem::RedirectUri);
        }
        let origin = Url::parse(&self.web_origin).map_err(|_| ConfigProblem::WebOrigin)?;
        if origin.origin().ascii_serialization() != self.web_origin {
            return Err(ConfigProblem::WebOrigin);
        }
        for url in [&self.issuer, &self.redirect_uri, &origin] {
            if url.scheme() != "https" && !is_loopback(url) {
                return Err(ConfigProblem::InsecureTransport);
            }
        }
        // An invite e-mail must never name the login client (s720-7): its redirect URIs are exact. Nor the
        // provisioning client (s740-5, ADR-0017 D4.6): it has a service account.
        let invite = self.invite_client_id.trim();
        if invite.is_empty()
            || invite == self.login_client.client_id.trim()
            || invite == self.provisioning_client.client_id.trim()
        {
            return Err(ConfigProblem::InviteClient);
        }
        Ok(())
    }

    /// `(server base, realm name)` of the issuer: `https://h/realms/r` → (`https://h/`, `r`).
    pub(crate) fn realm(&self) -> Option<(Url, String)> {
        realm_parts(&self.issuer)
    }

    /// `{issuer}/protocol/openid-connect/<endpoint>`.
    pub(crate) fn oidc_endpoint(&self, endpoint: &str) -> Url {
        let mut url = self.issuer.clone();
        if let Ok(mut segments) = url.path_segments_mut() {
            segments
                .pop_if_empty()
                .extend(["protocol", "openid-connect", endpoint]);
        }
        url
    }

    /// The web page an invite e-mail ends at: `{web_origin}/invite/accept?token=<token>`
    /// (ADR-0017 D4.5). The page sends the token to `POST /v1/auth/invite`.
    pub(crate) fn invite_accept_url(&self, token: &str) -> Option<Url> {
        let mut url = Url::parse(&self.web_origin).ok()?;
        url.set_path(INVITE_ACCEPT_PATH);
        url.query_pairs_mut().append_pair("token", token);
        Some(url)
    }

    /// The issuer as the ID token carries it (no trailing slash).
    pub(crate) fn issuer_str(&self) -> &str {
        self.issuer.as_str().trim_end_matches('/')
    }
}

fn realm_parts(issuer: &Url) -> Option<(Url, String)> {
    if !matches!(issuer.scheme(), "http" | "https")
        || issuer.query().is_some()
        || issuer.fragment().is_some()
        || issuer.host_str().is_none()
    {
        return None;
    }
    let segments: Vec<&str> = issuer.path_segments()?.filter(|s| !s.is_empty()).collect();
    let [prefix @ .., "realms", realm] = segments.as_slice() else {
        return None;
    };
    if realm.is_empty()
        || !realm
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let mut base = issuer.clone();
    base.set_path(&format!("{}/", prefix.join("/")));
    Some((base, (*realm).to_owned()))
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => domain == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(issuer: &str) -> IdentityConfig {
        IdentityConfig {
            issuer: Url::parse(issuer).unwrap(),
            login_client: ClientCredentials {
                client_id: "datropix-api".into(),
                client_secret: Secret::new("placeholder-secret"),
            },
            provisioning_client: ClientCredentials {
                client_id: "datropix-provisioning".into(),
                client_secret: Secret::new("placeholder-secret"),
            },
            redirect_uri: Url::parse("https://app.example/auth/callback").unwrap(),
            web_origin: "https://app.example".into(),
            client_kinds: ClientKinds::web_only("datropix-api"),
            invite_client_id: DEFAULT_INVITE_CLIENT_ID.into(),
        }
    }

    #[test]
    fn client_kinds_answer_only_configured_client_ids_exactly() {
        let web = ClientKinds::web_only("datropix-api");
        assert_eq!(web.kind_of("datropix-api"), Some(ClientKind::Web));
        for unknown in [
            "",
            "datropix-app",
            "Datropix-api",
            "datropix-api ",
            "datropix",
        ] {
            assert_eq!(web.kind_of(unknown), None, "{unknown:?}");
        }
        let both = ClientKinds::new([
            ("datropix-api".to_owned(), ClientKind::Web),
            ("datropix-app".to_owned(), ClientKind::MobileApp),
        ]);
        assert_eq!(both.kind_of("datropix-app"), Some(ClientKind::MobileApp));
        assert_eq!(both.kind_of("datropix-api"), Some(ClientKind::Web));
        assert_eq!(ClientKinds::default().kind_of("datropix-api"), None);
    }

    #[test]
    fn issuer_shapes() {
        assert!(
            config("https://auth.example/realms/datropix")
                .validate()
                .is_ok()
        );
        assert!(
            config("https://auth.example/kc/realms/datropix")
                .validate()
                .is_ok()
        );
        for bad in [
            "https://auth.example/",
            "https://auth.example/realms/",
            "https://auth.example/realms/datropix/extra",
            "https://auth.example/realms/data%2Fx",
            "https://auth.example/realms/datropix?x=1",
            "ftp://auth.example/realms/datropix",
        ] {
            assert_eq!(config(bad).validate(), Err(ConfigProblem::Issuer), "{bad}");
        }
        assert_eq!(
            config("http://auth.example/realms/datropix").validate(),
            Err(ConfigProblem::InsecureTransport)
        );
        assert!(
            config("http://127.0.0.1:58080/realms/datropix")
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn endpoints_come_from_the_issuer_only() {
        let config = config("https://auth.example/kc/realms/datropix");
        assert_eq!(
            config.oidc_endpoint("token").as_str(),
            "https://auth.example/kc/realms/datropix/protocol/openid-connect/token"
        );
        let (base, realm) = config.realm().unwrap();
        assert_eq!(base.as_str(), "https://auth.example/kc/");
        assert_eq!(realm, "datropix");
        assert_eq!(
            config.issuer_str(),
            "https://auth.example/kc/realms/datropix"
        );
    }

    #[test]
    fn invite_links_end_at_the_web_accept_page() {
        let mut config = config("https://auth.example/realms/datropix");
        config.web_origin = "https://app.example".into();
        let url = config.invite_accept_url("abc_-123").unwrap();
        assert_eq!(
            url.as_str(),
            "https://app.example/invite/accept?token=abc_-123"
        );
    }

    #[test]
    fn web_origin_is_exact() {
        let mut c = config("https://auth.example/realms/datropix");
        for bad in [
            "https://app.example/",
            "https://app.example/x",
            "app.example",
        ] {
            c.web_origin = bad.into();
            assert_eq!(c.validate(), Err(ConfigProblem::WebOrigin), "{bad}");
        }
    }

    #[test]
    fn the_invite_client_is_set_and_is_not_the_login_client() {
        let mut c = config("https://auth.example/realms/datropix");
        assert!(c.validate().is_ok());
        for bad in ["", "   ", "datropix-api", " datropix-api "] {
            c.invite_client_id = bad.into();
            assert_eq!(c.validate(), Err(ConfigProblem::InviteClient), "{bad:?}");
        }
        c.invite_client_id = "datropix-invite-staging".into();
        assert!(c.validate().is_ok());
    }

    /// s740-5 (ADR-0017 D4.6): the provisioning client has a service account; an e-mail never names it.
    #[test]
    fn the_invite_client_is_not_the_provisioning_client() {
        let mut c = config("https://auth.example/realms/datropix");
        let provisioning = c.provisioning_client.client_id.clone();
        assert_ne!(provisioning, c.login_client.client_id);
        for bad in [provisioning.clone(), format!(" {provisioning} ")] {
            c.invite_client_id = bad.clone();
            assert_eq!(c.validate(), Err(ConfigProblem::InviteClient), "{bad:?}");
        }
    }

    #[test]
    fn secrets_are_not_printed() {
        let c = config("https://auth.example/realms/datropix");
        assert!(!format!("{c:?}").contains("placeholder-secret"));
    }
}
