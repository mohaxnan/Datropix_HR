//! The settings of file storage (documented in the root `.env.example` and
//! `infra/docker/storage/README.md`). Pure: the caller passes a lookup, so this crate reads no
//! environment itself. Errors name the setting and never echo its value.
//!
//! An empty value means "not set". Files work only when storage AND a scanner are set; otherwise
//! the file endpoints answer 503 and the rest of the API runs.

use std::fmt;

use url::{Host, Url};

use crate::scan::ScannerKind;

pub const ENDPOINT: &str = "FILES_S3_ENDPOINT";
pub const REGION: &str = "FILES_S3_REGION";
pub const BUCKET: &str = "FILES_S3_BUCKET";
pub const ACCESS_KEY_ID: &str = "FILES_S3_ACCESS_KEY_ID";
pub const SECRET_ACCESS_KEY: &str = "FILES_S3_SECRET_ACCESS_KEY";
pub const SCANNER: &str = "FILES_SCANNER";
/// Set by AWS ECS on a task with a role; used only when no access key is set.
pub const CONTAINER_CREDENTIALS: &str = "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI";

/// A setting that cannot be used. The process must refuse to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingError {
    pub name: &'static str,
    pub reason: &'static str,
}

impl fmt::Display for SettingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid configuration: {} {}", self.name, self.reason)
    }
}

impl std::error::Error for SettingError {}

/// Where the objects are. `Debug` never shows the secret key.
#[derive(Clone, PartialEq, Eq)]
pub struct S3Settings {
    /// `None` = AWS S3 itself; a value means an S3-compatible server, addressed path-style.
    pub endpoint: Option<String>,
    pub region: String,
    pub bucket: String,
    /// Key id and secret. `None` = the machine's role (AWS).
    pub access_key: Option<(String, String)>,
    pub container_credentials: Option<String>,
}

impl fmt::Debug for S3Settings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("S3Settings")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field(
                "access_key",
                &self.access_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish_non_exhaustive()
    }
}

/// What the environment says about files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilesConfig {
    pub storage: Option<S3Settings>,
    pub scanner: Option<ScannerKind>,
}

/// Both halves are set: files can work (the encryption keys are the caller's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyConfig {
    pub storage: S3Settings,
    pub scanner: ScannerKind,
}

impl FilesConfig {
    /// Reads the settings. `local_work` = the process runs in the `local` or `test` environment;
    /// anywhere else the test scanner is an error, whatever the other settings say.
    pub fn from_lookup(
        get: impl Fn(&str) -> Option<String>,
        local_work: bool,
    ) -> Result<Self, SettingError> {
        let get = |name: &str| {
            get(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let scanner = match get(SCANNER).as_deref() {
            None => None,
            Some("test") if local_work => Some(ScannerKind::Test),
            Some("test") => {
                return Err(SettingError {
                    name: SCANNER,
                    reason: "must not be `test` outside APP_ENV local or test: that scanner checks nothing",
                });
            }
            Some(_) => {
                return Err(SettingError {
                    name: SCANNER,
                    reason: "must be empty or `test`",
                });
            }
        };
        Ok(FilesConfig {
            storage: storage(&get)?,
            scanner,
        })
    }

    /// `Some` when files can work.
    pub fn ready(&self) -> Option<ReadyConfig> {
        Some(ReadyConfig {
            storage: self.storage.clone()?,
            scanner: self.scanner?,
        })
    }
}

fn storage(get: &impl Fn(&str) -> Option<String>) -> Result<Option<S3Settings>, SettingError> {
    let endpoint = get(ENDPOINT);
    let region = get(REGION);
    let bucket = get(BUCKET);
    let key_id = get(ACCESS_KEY_ID);
    let secret = get(SECRET_ACCESS_KEY);
    if [&endpoint, &region, &bucket, &key_id, &secret]
        .iter()
        .all(|value| value.is_none())
    {
        return Ok(None);
    }
    let required = |value: Option<String>, name| {
        value.ok_or(SettingError {
            name,
            reason: "is required when file storage is set",
        })
    };
    let region = required(region, REGION)?;
    let bucket = required(bucket, BUCKET)?;
    let access_key = match (key_id, secret) {
        (Some(id), Some(secret)) => Some((id, secret)),
        (None, None) => None,
        (Some(_), None) => {
            return Err(SettingError {
                name: SECRET_ACCESS_KEY,
                reason: "is required together with FILES_S3_ACCESS_KEY_ID",
            });
        }
        (None, Some(_)) => {
            return Err(SettingError {
                name: ACCESS_KEY_ID,
                reason: "is required together with FILES_S3_SECRET_ACCESS_KEY",
            });
        }
    };
    if let Some(endpoint) = &endpoint {
        check_endpoint(endpoint)?;
        // Never send the machine's AWS role credentials to another server.
        if access_key.is_none() {
            return Err(SettingError {
                name: ACCESS_KEY_ID,
                reason: "is required with FILES_S3_ENDPOINT",
            });
        }
    }
    Ok(Some(S3Settings {
        endpoint,
        region,
        bucket,
        access_key,
        container_credentials: get(CONTAINER_CREDENTIALS),
    }))
}

/// https anywhere, plain http on a loopback address only (the rule of `OIDC_ISSUER`).
fn check_endpoint(endpoint: &str) -> Result<(), SettingError> {
    let refuse = |reason| {
        Err(SettingError {
            name: ENDPOINT,
            reason,
        })
    };
    let Ok(url) = Url::parse(endpoint) else {
        return refuse("is not a web address");
    };
    let bare = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path() == "/";
    match (url.scheme(), bare) {
        (_, false) => refuse("must be a server address only (no user, path or query)"),
        ("https", _) => Ok(()),
        ("http", _) if is_loopback(&url) => Ok(()),
        ("http", _) => refuse("must use https outside loopback addresses"),
        _ => refuse("must use https"),
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: &[(&str, &str)] = &[
        (ENDPOINT, "http://127.0.0.1:58334"),
        (REGION, "us-east-1"),
        (BUCKET, "datropix-files"),
        (ACCESS_KEY_ID, "synthetic-id"),
        (SECRET_ACCESS_KEY, "synthetic-secret"),
        (SCANNER, "test"),
    ];

    fn read(
        base: &[(&str, &str)],
        changes: &[(&str, &str)],
        local: bool,
    ) -> Result<FilesConfig, SettingError> {
        FilesConfig::from_lookup(
            |name| {
                changes
                    .iter()
                    .chain(base)
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            },
            local,
        )
    }

    fn refused(changes: &[(&str, &str)], local: bool) -> &'static str {
        read(LOCAL, changes, local).unwrap_err().name
    }

    #[test]
    fn empty_means_not_set() {
        assert_eq!(read(&[], &[], false).unwrap(), FilesConfig::default());
        let blank: Vec<(&str, &str)> = LOCAL.iter().map(|(name, _)| (*name, "  ")).collect();
        let config = read(&blank, &[], false).unwrap();
        assert_eq!(config, FilesConfig::default());
        assert!(config.ready().is_none());
    }

    #[test]
    fn the_local_settings_are_ready() {
        let ready = read(LOCAL, &[], true).unwrap().ready().unwrap();
        assert_eq!(ready.scanner, ScannerKind::Test);
        assert_eq!(ready.storage.bucket, "datropix-files");
    }

    #[test]
    fn storage_without_a_scanner_is_valid_but_not_ready() {
        let config = read(LOCAL, &[(SCANNER, "")], false).unwrap();
        assert!(config.storage.is_some());
        assert!(config.ready().is_none());
    }

    #[test]
    fn the_test_scanner_is_refused_outside_local_work_even_without_storage() {
        assert_eq!(refused(&[], false), SCANNER);
        assert_eq!(
            read(&[(SCANNER, "test")], &[], false).unwrap_err().name,
            SCANNER
        );
        assert_eq!(refused(&[(SCANNER, "clamav")], true), SCANNER);
    }

    #[test]
    fn plain_http_is_for_loopback_only() {
        for ok in [
            "http://localhost:9000",
            "http://127.0.0.1:9000/",
            "http://[::1]:9000",
            "https://storage.example.test",
        ] {
            assert!(read(LOCAL, &[(ENDPOINT, ok)], true).is_ok(), "{ok}");
        }
        for bad in [
            "http://storage.example.test",
            "http://10.0.0.5:9000",
            "http://localhost.example.test",
            "ftp://127.0.0.1",
            "https://user:pass@storage.example.test",
            "https://storage.example.test/bucket",
            "not an address",
        ] {
            assert_eq!(refused(&[(ENDPOINT, bad)], true), ENDPOINT, "{bad}");
        }
    }

    #[test]
    fn half_a_setting_is_refused() {
        assert_eq!(refused(&[(REGION, "")], true), REGION);
        assert_eq!(refused(&[(BUCKET, "")], true), BUCKET);
        assert_eq!(refused(&[(ACCESS_KEY_ID, "")], true), ACCESS_KEY_ID);
        assert_eq!(refused(&[(SECRET_ACCESS_KEY, "")], true), SECRET_ACCESS_KEY);
        // Another server never gets the machine's role.
        assert_eq!(
            refused(&[(ACCESS_KEY_ID, ""), (SECRET_ACCESS_KEY, "")], true),
            ACCESS_KEY_ID
        );
    }

    #[test]
    fn aws_itself_needs_no_endpoint_and_no_keys() {
        let config = read(
            &[(REGION, "me-central-1"), (BUCKET, "datropix-files")],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(config.storage.unwrap().access_key, None);
    }

    #[test]
    fn neither_debug_nor_errors_show_a_secret() {
        let config = read(LOCAL, &[], true).unwrap();
        assert!(!format!("{config:?}").contains("synthetic-"));
        let error = read(LOCAL, &[(ENDPOINT, "http://secret.example.test")], true).unwrap_err();
        assert!(!error.to_string().contains("secret.example"));
    }
}
