//! Identity configuration: where Keycloak is, who we are to it, which browser origin we serve.
//!
//! Plain values: the api reads them from the environment (`bins/api/src/config.rs`). Every outbound
//! URL is derived from [`IdentityConfig::issuer`] only (ADR-0017 D2.1 allow-list, AC-I5): nothing
//! is ever taken from a request or from a Keycloak response (no discovery document is fetched).

use std::fmt;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityConfig {
    /// The realm issuer exactly as the ID token's `iss`, e.g. `https://auth.example/realms/datropix`.
    pub issuer: Url,
    /// The login client (ADR-0017 D2.1: confidential, code + PKCE, no service account).
    pub login_client: ClientCredentials,
    /// The provisioning client (D4.6); this part uses it only to delete a Keycloak user session at
    /// logout (D2.10).
    pub provisioning_client: ClientCredentials,
    /// The one exact redirect URI registered on the login client: the web callback route (D2.5).
    pub redirect_uri: Url,
    /// The web app's origin (`scheme://host[:port]`). Every state-changing request that carries
    /// our cookies must send exactly this `Origin` (AC-C1–C3).
    pub web_origin: String,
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
        }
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
    fn secrets_are_not_printed() {
        let c = config("https://auth.example/realms/datropix");
        assert!(!format!("{c:?}").contains("placeholder-secret"));
    }
}
