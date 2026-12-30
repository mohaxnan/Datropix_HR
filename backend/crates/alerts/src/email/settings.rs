//! The company's e-mail settings (card T-0173 S1): on / off, which server sends, which notice kinds
//! go by mail, the digest hour and day — company settings `alerts.email.*` of the tenancy module —
//! and the company's own SMTP server (`email_transports`, password in the secret store). One typed
//! object for `GET` / `PUT /v1/alerts/email/settings`, permission [`EMAIL_MANAGE`].
//!
//! The password is write-only (E8): `smtp.password` absent = keep, a value = a new secret version;
//! the answer only says `password_set`. It is never logged, never in an audit before/after (the
//! secret store audits its own write by NAME), never in a job payload.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::{Database, TenantTx};
use kernel::{AppError, FieldError, Timestamp};
use lettre::Address;
use secrets::{Keyring, SecretName};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tenancy::settings::{
    EMAIL_DIGEST_HOUR, EMAIL_DIGEST_HOUR_RANGE, EMAIL_ENABLED, EMAIL_KIND_LIST, EMAIL_TRANSPORT,
    EMAIL_WEEKLY_DAY, EMAIL_WEEKLY_DAY_RANGE,
};
use zeroize::Zeroizing;

use super::address::{self, AddressRefusal};
use super::{EMAIL_KINDS, MailPolicy, SMTP_PASSWORD_SECRET, email_kind};
use crate::{EMAIL_MANAGE, NotificationKind, query_failed};

/// Audit action of a settings change (before / after without the password).
pub const SETTINGS_CHANGE: Action = Action::new("alerts.email.settings");

/// Longest SMTP password accepted.
pub const MAX_PASSWORD_CHARS: usize = 512;

/// Which server sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmailTransportKind {
    /// The company's own SMTP account (orch Q1 2026-12-21: the production sender).
    Company,
    /// A platform sender: refused (`NOT_AVAILABLE`) while the deployment has none.
    Platform,
}

impl EmailTransportKind {
    fn code(self) -> &'static str {
        match self {
            EmailTransportKind::Company => "COMPANY",
            EmailTransportKind::Platform => "PLATFORM",
        }
    }
}

/// How the connection is encrypted. Plain SMTP is never a choice (E9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum SmtpSecurity {
    /// Connect, then upgrade with STARTTLS (ports 587, 25, 2525).
    #[serde(rename = "STARTTLS")]
    StartTls,
    /// TLS from the first byte (port 465).
    #[serde(rename = "TLS")]
    Tls,
}

impl SmtpSecurity {
    pub fn code(self) -> &'static str {
        match self {
            SmtpSecurity::StartTls => "STARTTLS",
            SmtpSecurity::Tls => "TLS",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "STARTTLS" => Some(SmtpSecurity::StartTls),
            "TLS" => Some(SmtpSecurity::Tls),
            _ => None,
        }
    }
}

/// The result of the last test mail, reset to `UNTESTED` when the server is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransportState {
    Untested,
    Ok,
    AuthFailed,
    Unreachable,
}

impl TransportState {
    pub const fn db_value(self) -> &'static str {
        match self {
            TransportState::Untested => "UNTESTED",
            TransportState::Ok => "OK",
            TransportState::AuthFailed => "AUTH_FAILED",
            TransportState::Unreachable => "UNREACHABLE",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            TransportState::Untested,
            TransportState::Ok,
            TransportState::AuthFailed,
            TransportState::Unreachable,
        ]
        .into_iter()
        .find(|state| state.db_value() == value)
    }
}

/// The company's SMTP server as `GET` shows it: never the password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SmtpServer {
    pub host: String,
    /// 25, 465, 587 or 2525.
    pub port: i32,
    pub security: SmtpSecurity,
    /// Sign-in name; null = the server takes mail without AUTH.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub username: Option<String>,
    pub from_address: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub from_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub from_name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reply_to: Option<String>,
    /// A password is stored. The password itself is never returned.
    pub password_set: bool,
    pub transport_state: TransportState,
    /// When the last test mail was accepted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub verified_at: Option<Timestamp>,
}

/// One kind of notice and whether it goes by e-mail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailKindSetting {
    pub kind: NotificationKind,
    pub enabled: bool,
    /// The person cannot mute it (the approver's own queue).
    pub mandatory: bool,
}

/// The company's e-mail settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailSettings {
    pub enabled: bool,
    pub transport: EmailTransportKind,
    /// The company's own server; null = none saved.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub smtp: Option<SmtpServer>,
    /// Every kind that can go by e-mail, in a fixed order (approvals first).
    pub kinds: Vec<EmailKindSetting>,
    /// Hour of the daily and weekly digest, Asia/Riyadh (0–23).
    pub digest_hour: i32,
    /// Day of the weekly digest, 0 = Sunday … 6 = Saturday.
    pub weekly_day: i32,
    /// The deployment has a platform sender (none is planned: always false).
    pub platform_sender_available: bool,
}

/// The server as `PUT` takes it. `password`: absent = keep the stored one, a value = replace it;
/// `username` null = no AUTH (the stored password is removed). The read-only fields of the `GET`
/// shape may be sent back; they are ignored.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SmtpServerInput {
    pub host: String,
    pub port: i32,
    pub security: SmtpSecurity,
    #[serde(default)]
    pub username: Option<String>,
    /// Write-only, 1–512 characters; absent = keep the stored password, allowed only while host, port,
    /// security and username stay the same (else 400 `smtp.password` REQUIRED: s727-1).
    #[serde(default)]
    pub password: Option<String>,
    pub from_address: String,
    #[serde(default)]
    pub from_name_ar: Option<String>,
    #[serde(default)]
    pub from_name_en: Option<String>,
    #[serde(default)]
    pub reply_to: Option<String>,
    /// Read-only, ignored.
    #[serde(default)]
    pub password_set: Option<bool>,
    /// Read-only, ignored.
    #[serde(default)]
    pub transport_state: Option<TransportState>,
    /// Read-only, ignored.
    #[serde(default)]
    pub verified_at: Option<String>,
}

/// Never prints the password.
impl std::fmt::Debug for SmtpServerInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpServerInput")
            .field("port", &self.port)
            .field("security", &self.security)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

/// A kind and whether the company sends it by e-mail. `mandatory` is read-only, ignored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmailKindChoice {
    /// A kind code of the e-mail list; another code → `kinds[i].kind` UNKNOWN_KIND.
    pub kind: String,
    pub enabled: bool,
    #[serde(default)]
    pub mandatory: Option<bool>,
}

/// `PUT /v1/alerts/email/settings`: the same shape as the answer of `GET`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmailSettingsUpdate {
    pub enabled: bool,
    pub transport: EmailTransportKind,
    /// null = no company server (the saved one and its password are removed).
    #[serde(default)]
    pub smtp: Option<SmtpServerInput>,
    /// Kinds not listed are off.
    pub kinds: Vec<EmailKindChoice>,
    pub digest_hour: i32,
    pub weekly_day: i32,
    /// Read-only, ignored.
    #[serde(default)]
    pub platform_sender_available: Option<bool>,
}

/// One `email_transports` row.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub(crate) struct TransportRow {
    pub host: String,
    pub port: i32,
    pub security: String,
    pub username: Option<String>,
    pub from_address: String,
    pub from_name_ar: Option<String>,
    pub from_name_en: Option<String>,
    pub reply_to: Option<String>,
    pub password_set: bool,
    pub transport_state: String,
    pub verified_at: Option<DateTime<Utc>>,
}

impl TransportRow {
    fn view(&self) -> Result<SmtpServer, AppError> {
        let corrupt = || {
            tracing::error!("email_transports row with an unknown code");
            AppError::internal()
        };
        Ok(SmtpServer {
            host: self.host.clone(),
            port: self.port,
            security: SmtpSecurity::from_db(&self.security).ok_or_else(corrupt)?,
            username: self.username.clone(),
            from_address: self.from_address.clone(),
            from_name_ar: self.from_name_ar.clone(),
            from_name_en: self.from_name_en.clone(),
            reply_to: self.reply_to.clone(),
            password_set: self.password_set,
            transport_state: TransportState::from_db(&self.transport_state).ok_or_else(corrupt)?,
            verified_at: self.verified_at.map(Timestamp::from),
        })
    }

    /// Where the stored password would be sent (host, port, security, user name) equals the checked input.
    fn same_endpoint(&self, input: &CheckedServer) -> bool {
        self.host == input.host
            && self.port == input.port
            && self.security == input.security.code()
            && self.username == input.username
    }

    /// The server fields (not state, not password) equal the checked input.
    fn same_server(&self, input: &CheckedServer) -> bool {
        self.same_endpoint(input)
            && self.from_address == input.from_address
            && self.from_name_ar == input.from_name_ar
            && self.from_name_en == input.from_name_en
            && self.reply_to == input.reply_to
    }
}

/// `SELECT … FROM email_transports WHERE tenant_id = $1`.
macro_rules! transport_select {
    () => {
        "SELECT host, port, security, username, from_address, from_name_ar, from_name_en, reply_to, \
         password_set, transport_state, verified_at FROM email_transports WHERE tenant_id = $1"
    };
}
const TRANSPORT: &str = transport_select!();
const TRANSPORT_FOR_UPDATE: &str = concat!(transport_select!(), " FOR UPDATE");

/// The saved server of the transaction's tenant.
pub(crate) async fn transport(tx: &mut TenantTx) -> Result<Option<TransportRow>, AppError> {
    sqlx::query_as(TRANSPORT)
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read email transport"))
}

/// The company sends notices of `kind` by e-mail today: it is on, for this kind, with a server that accepts the sign-in.
/// No permission check: it tells no address and no server.
pub async fn sends(tx: &mut TenantTx, kind: NotificationKind) -> Result<bool, AppError> {
    let keys = company_keys(tx).await?;
    if !keys.enabled || keys.transport != EmailTransportKind::Company || !keys.kinds.contains(&kind)
    {
        return Ok(false);
    }
    Ok(transport(tx)
        .await?
        .is_some_and(|server| server.transport_state != TransportState::AuthFailed.db_value()))
}

/// The company keys, read in the transaction (for jobs too).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanyEmailKeys {
    pub enabled: bool,
    pub transport: EmailTransportKind,
    pub kinds: Vec<NotificationKind>,
    pub digest_hour: i32,
    pub weekly_day: i32,
}

const KEYS: [&str; 5] = [
    EMAIL_ENABLED,
    EMAIL_KIND_LIST,
    EMAIL_TRANSPORT,
    EMAIL_DIGEST_HOUR,
    EMAIL_WEEKLY_DAY,
];

pub async fn company_keys(tx: &mut TenantTx) -> Result<CompanyEmailKeys, AppError> {
    let values = tenancy::settings::own_endpoint_values(tx, &KEYS).await?;
    let int = |value: &Value| {
        value
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(0)
    };
    Ok(CompanyEmailKeys {
        enabled: values[0].as_bool().unwrap_or(false),
        kinds: values[1]
            .as_array()
            .map(|codes| {
                codes
                    .iter()
                    .filter_map(|code| code.as_str().and_then(NotificationKind::from_db))
                    .collect()
            })
            .unwrap_or_default(),
        transport: if values[2].as_str() == Some("PLATFORM") {
            EmailTransportKind::Platform
        } else {
            EmailTransportKind::Company
        },
        digest_hour: int(&values[3]),
        weekly_day: int(&values[4]),
    })
}

/// Needs `alerts.email.manage`.
pub async fn get(database: &Database, caller: &Caller<'_>) -> Result<EmailSettings, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let settings = current(&mut tx).await?;
    tx.commit().await?;
    Ok(settings)
}

async fn current(tx: &mut TenantTx) -> Result<EmailSettings, AppError> {
    let keys = company_keys(tx).await?;
    let smtp = transport(tx).await?.map(|row| row.view()).transpose()?;
    Ok(EmailSettings {
        enabled: keys.enabled,
        transport: keys.transport,
        smtp,
        kinds: EMAIL_KINDS
            .iter()
            .map(|(kind, mandatory)| EmailKindSetting {
                kind: *kind,
                enabled: keys.kinds.contains(kind),
                mandatory: *mandatory,
            })
            .collect(),
        digest_hour: keys.digest_hour,
        weekly_day: keys.weekly_day,
        platform_sender_available: false,
    })
}

/// The server input after the checks: trimmed, optional texts empty → none.
#[derive(Clone, PartialEq, Eq)]
struct CheckedServer {
    host: String,
    port: i32,
    security: SmtpSecurity,
    username: Option<String>,
    password: Option<Zeroizing<String>>,
    from_address: String,
    from_name_ar: Option<String>,
    from_name_en: Option<String>,
    reply_to: Option<String>,
}

/// Never prints the password.
impl std::fmt::Debug for CheckedServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckedServer")
            .field("port", &self.port)
            .field("security", &self.security)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

fn field(field: impl Into<String>, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.to_owned(),
    }
}

fn optional_text(value: Option<&String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// The shape checks of `input` (no DNS): every problem, or the trimmed values and the kind list.
fn check_input(
    input: &EmailSettingsUpdate,
) -> Result<(Option<CheckedServer>, Vec<NotificationKind>), AppError> {
    let mut problems = Vec::new();
    if input.transport == EmailTransportKind::Platform {
        problems.push(field("transport", "NOT_AVAILABLE"));
    }
    let (min, max) = EMAIL_DIGEST_HOUR_RANGE;
    if !(min..=max).contains(&i64::from(input.digest_hour)) {
        problems.push(field("digest_hour", "OUT_OF_RANGE"));
    }
    let (min, max) = EMAIL_WEEKLY_DAY_RANGE;
    if !(min..=max).contains(&i64::from(input.weekly_day)) {
        problems.push(field("weekly_day", "OUT_OF_RANGE"));
    }
    let mut kinds = Vec::new();
    let mut seen = Vec::new();
    for (index, choice) in input.kinds.iter().enumerate() {
        let kind =
            NotificationKind::from_db(&choice.kind).filter(|kind| email_kind(*kind).is_some());
        match kind {
            None => problems.push(field(format!("kinds[{index}].kind"), "UNKNOWN_KIND")),
            Some(kind) if seen.contains(&kind) => {
                problems.push(field(format!("kinds[{index}].kind"), "DUPLICATE"));
            }
            Some(kind) => {
                seen.push(kind);
                if choice.enabled {
                    kinds.push(kind);
                }
            }
        }
    }
    // The list is stored in the catalog order.
    kinds.sort_by_key(|kind| EMAIL_KINDS.iter().position(|(one, _)| one == kind));
    let server = input
        .smtp
        .as_ref()
        .map(|smtp| check_server(smtp, &mut problems));
    if server.is_none() && input.enabled && input.transport == EmailTransportKind::Company {
        problems.push(field("smtp", "REQUIRED"));
    }
    if problems.is_empty() {
        Ok((server, kinds))
    } else {
        Err(AppError::validation(problems))
    }
}

fn check_server(input: &SmtpServerInput, problems: &mut Vec<FieldError>) -> CheckedServer {
    let host = input.host.trim().to_ascii_lowercase();
    if host.is_empty() {
        problems.push(field("smtp.host", "REQUIRED"));
    } else if !address::host_is_well_formed(&host) {
        problems.push(field("smtp.host", "INVALID"));
    }
    if !address::port_allowed(i64::from(input.port)) {
        problems.push(field("smtp.port", "NOT_ALLOWED"));
    }
    let username = optional_text(input.username.as_ref());
    if username
        .as_ref()
        .is_some_and(|name| name.chars().count() > 254 || name.chars().any(char::is_control))
    {
        problems.push(field("smtp.username", "INVALID"));
    }
    let password = input
        .password
        .as_ref()
        .map(|text| Zeroizing::new(text.clone()));
    if let Some(password) = &password {
        let length = password.chars().count();
        if length == 0 || length > MAX_PASSWORD_CHARS || password.chars().any(char::is_control) {
            problems.push(field("smtp.password", "INVALID"));
        }
        if username.is_none() {
            problems.push(field("smtp.username", "REQUIRED"));
        }
    }
    let from_address = input.from_address.trim().to_owned();
    if !is_address(&from_address) {
        problems.push(field("smtp.from_address", "INVALID"));
    }
    let reply_to = optional_text(input.reply_to.as_ref());
    if reply_to.as_ref().is_some_and(|reply| !is_address(reply)) {
        problems.push(field("smtp.reply_to", "INVALID"));
    }
    let from_name_ar = optional_text(input.from_name_ar.as_ref());
    let from_name_en = optional_text(input.from_name_en.as_ref());
    for (name, value) in [
        ("smtp.from_name_ar", &from_name_ar),
        ("smtp.from_name_en", &from_name_en),
    ] {
        if value
            .as_ref()
            .is_some_and(|text| text.chars().count() > 100 || text.chars().any(char::is_control))
        {
            problems.push(field(name, "INVALID"));
        }
    }
    CheckedServer {
        host,
        port: input.port,
        security: input.security,
        username,
        password,
        from_address,
        from_name_ar,
        from_name_en,
        reply_to,
    }
}

/// An address lettre accepts, ASCII only, at most 254 characters.
fn is_address(text: &str) -> bool {
    text.len() <= 254 && text.is_ascii() && text.parse::<Address>().is_ok()
}

/// Needs `alerts.email.manage`. Validates, checks the host against E9 (`smtp.host`
/// FORBIDDEN_ADDRESS / UNRESOLVABLE), saves the server, the password (secret store) and the company
/// keys in one transaction, and audits the change without the password. A changed server is
/// `UNTESTED` again. `keyring` is needed only to store or remove a password.
pub async fn update(
    database: &Database,
    keyring: Option<&Keyring>,
    policy: MailPolicy,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &EmailSettingsUpdate,
) -> Result<EmailSettings, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let (server, kinds) = check_input(input)?;
    if let Some(server) = &server {
        let port = u16::try_from(server.port).map_err(|_| AppError::internal())?;
        if let Err(refusal) = address::resolve_checked(&server.host, port, policy).await {
            if refusal == AddressRefusal::Forbidden {
                tracing::warn!("email settings: the SMTP host resolves to a forbidden address");
            }
            return Err(AppError::validation(vec![field(
                "smtp.host",
                refusal.code(),
            )]));
        }
    }

    let before = current(&mut tx).await?;
    let saved: Option<TransportRow> = sqlx::query_as(TRANSPORT_FOR_UPDATE)
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("lock email transport"))?;
    let actor = Actor::from_principal(&caller.principal);
    let secret = SecretName::new(SMTP_PASSWORD_SECRET).map_err(AppError::from)?;
    let password_changed = match &server {
        None => {
            let had_password = saved.as_ref().is_some_and(|row| row.password_set);
            if had_password {
                require_keyring(keyring)?
                    .revoke_secret(&mut tx, &secret, &actor, meta)
                    .await?;
            }
            sqlx::query("DELETE FROM email_transports WHERE tenant_id = $1")
                .bind(tx.tenant().tenant_id.as_uuid())
                .execute(&mut *tx)
                .await
                .map_err(query_failed("delete email transport"))?;
            had_password
        }
        Some(server) => {
            let store = SecretStore {
                keyring,
                actor: &actor,
                meta,
                secret: &secret,
            };
            save_server(&mut tx, &store, saved.as_ref(), server).await?
        }
    };

    let changes = [
        (EMAIL_ENABLED, json!(input.enabled)),
        (
            EMAIL_KIND_LIST,
            json!(kinds.iter().map(|kind| kind.db_value()).collect::<Vec<_>>()),
        ),
        (EMAIL_TRANSPORT, json!(input.transport.code())),
        (EMAIL_DIGEST_HOUR, json!(input.digest_hour)),
        (EMAIL_WEEKLY_DAY, json!(input.weekly_day)),
    ];
    tenancy::settings::write_own_endpoint_keys(&mut tx, &actor, meta, &changes).await?;
    let after = current(&mut tx).await?;
    // S2: the per-minute collector runs while e-mail is on (switched on again = from now).
    super::outbox::ensure_setup(&mut tx, before.enabled, after.enabled, Utc::now()).await?;
    if after.smtp != before.smtp || password_changed {
        audit::record(
            &mut tx,
            &actor,
            meta,
            AuditEvent {
                action: SETTINGS_CHANGE,
                entity_type: "email_settings",
                entity_id: None,
                before: Some(json!({"smtp": audit_view(&before)})),
                after: Some(
                    json!({"smtp": audit_view(&after), "password_changed": password_changed}),
                ),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// The server part of the audit row: the GET view (no password, by construction).
fn audit_view(settings: &EmailSettings) -> Value {
    settings.smtp.as_ref().map_or(Value::Null, |smtp| {
        json!({
            "host": smtp.host, "port": smtp.port, "security": smtp.security.code(),
            "username": smtp.username, "from_address": smtp.from_address,
            "from_name_ar": smtp.from_name_ar, "from_name_en": smtp.from_name_en,
            "reply_to": smtp.reply_to, "password_set": smtp.password_set,
        })
    })
}

fn require_keyring(keyring: Option<&Keyring>) -> Result<&Keyring, AppError> {
    keyring.ok_or_else(|| {
        tracing::error!("email settings: no keyring in this process (SECRETS_KEK)");
        AppError::internal()
    })
}

/// What a password write needs.
struct SecretStore<'a> {
    keyring: Option<&'a Keyring>,
    actor: &'a Actor,
    meta: &'a RequestMeta,
    secret: &'a SecretName,
}

/// Inserts or updates the server row and the password. Returns whether the password changed.
async fn save_server(
    tx: &mut TenantTx,
    store: &SecretStore<'_>,
    saved: Option<&TransportRow>,
    server: &CheckedServer,
) -> Result<bool, AppError> {
    let had_password = saved.is_some_and(|row| row.password_set);
    let (password_set, password_changed) = match (&server.username, &server.password) {
        (None, _) => {
            if had_password {
                require_keyring(store.keyring)?
                    .revoke_secret(tx, store.secret, store.actor, store.meta)
                    .await?;
            }
            (false, had_password)
        }
        (Some(_), Some(password)) => {
            require_keyring(store.keyring)?
                .put_secret(
                    tx,
                    store.secret,
                    password.as_bytes(),
                    store.actor,
                    store.meta,
                )
                .await?;
            (true, true)
        }
        // s727-1: a stored password goes only to the server it was given for. Moving the host, port, security or
        // user name needs the password again, or an admin could point the host at his own server and receive it.
        (Some(_), None) if had_password && saved.is_some_and(|row| !row.same_endpoint(server)) => {
            return Err(AppError::validation(vec![field(
                "smtp.password",
                "REQUIRED",
            )]));
        }
        (Some(_), None) => (had_password, false),
    };
    // Saving the same server again also lifts a pause after a refused sign-in (E10: "until HR saves the
    // settings again").
    let paused =
        saved.is_some_and(|row| row.transport_state == TransportState::AuthFailed.db_value());
    if saved.is_some_and(|row| row.same_server(server)) && !password_changed && !paused {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO email_transports (tenant_id, host, port, security, username, from_address, from_name_ar, \
         from_name_en, reply_to, password_set) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT (tenant_id) DO UPDATE SET host = EXCLUDED.host, port = EXCLUDED.port, \
         security = EXCLUDED.security, username = EXCLUDED.username, from_address = EXCLUDED.from_address, \
         from_name_ar = EXCLUDED.from_name_ar, from_name_en = EXCLUDED.from_name_en, \
         reply_to = EXCLUDED.reply_to, password_set = EXCLUDED.password_set, transport_state = 'UNTESTED', \
         verified_at = NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&server.host)
    .bind(server.port)
    .bind(server.security.code())
    .bind(&server.username)
    .bind(&server.from_address)
    .bind(&server.from_name_ar)
    .bind(&server.from_name_en)
    .bind(&server.reply_to)
    .bind(password_set)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("save email transport"))?;
    Ok(password_changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> SmtpServerInput {
        SmtpServerInput {
            host: " SMTP.Example.com ".to_owned(),
            port: 587,
            security: SmtpSecurity::StartTls,
            username: Some("hr-notices@example.com".to_owned()),
            password: Some("marker-password-7".to_owned()),
            from_address: "hr-notices@example.com".to_owned(),
            from_name_ar: Some("الموارد البشرية".to_owned()),
            from_name_en: Some(" ".to_owned()),
            reply_to: None,
            password_set: Some(true),
            transport_state: Some(TransportState::Ok),
            verified_at: None,
        }
    }

    fn update_with(smtp: Option<SmtpServerInput>) -> EmailSettingsUpdate {
        let choice = |kind: &str, enabled| EmailKindChoice {
            kind: kind.to_owned(),
            enabled,
            mandatory: None,
        };
        EmailSettingsUpdate {
            enabled: true,
            transport: EmailTransportKind::Company,
            smtp,
            kinds: vec![
                choice("LETTER_READY", true),
                choice("APPROVAL_WAITING", true),
                choice("TASK_OVERDUE", false),
            ],
            digest_hour: 7,
            weekly_day: 0,
            platform_sender_available: Some(false),
        }
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|detail| (detail.field, detail.code))
            .collect()
    }

    #[test]
    fn a_good_input_is_trimmed_and_kinds_keep_the_catalog_order() {
        let (server, kinds) = check_input(&update_with(Some(server()))).unwrap();
        let server = server.unwrap();
        assert_eq!(server.host, "smtp.example.com");
        assert_eq!(server.from_name_en, None);
        assert_eq!(
            kinds,
            vec![
                NotificationKind::ApprovalWaiting,
                NotificationKind::LetterReady
            ]
        );
    }

    #[test]
    fn every_bad_field_is_named() {
        let mut bad = server();
        bad.host = "smtp.example.com:587".to_owned();
        bad.port = 1025;
        bad.from_address = "not an address".to_owned();
        bad.reply_to = Some("x@".to_owned());
        bad.username = None;
        bad.password = Some(String::new());
        let mut input = update_with(Some(bad));
        input.transport = EmailTransportKind::Platform;
        input.digest_hour = 24;
        input.weekly_day = -1;
        input.kinds.push(EmailKindChoice {
            kind: "BANK_ACCOUNT_CHANGED".to_owned(),
            enabled: true,
            mandatory: None,
        });
        input.kinds.push(EmailKindChoice {
            kind: "LETTER_READY".to_owned(),
            enabled: false,
            mandatory: None,
        });
        let problems = codes(check_input(&input).unwrap_err());
        let expected: Vec<(String, String)> = [
            ("transport", "NOT_AVAILABLE"),
            ("digest_hour", "OUT_OF_RANGE"),
            ("weekly_day", "OUT_OF_RANGE"),
            ("kinds[3].kind", "UNKNOWN_KIND"),
            ("kinds[4].kind", "DUPLICATE"),
            ("smtp.host", "INVALID"),
            ("smtp.port", "NOT_ALLOWED"),
            ("smtp.password", "INVALID"),
            ("smtp.username", "REQUIRED"),
            ("smtp.from_address", "INVALID"),
            ("smtp.reply_to", "INVALID"),
        ]
        .iter()
        .map(|(f, c)| ((*f).to_owned(), (*c).to_owned()))
        .collect();
        assert_eq!(problems, expected);
    }

    #[test]
    fn sending_needs_a_server() {
        let problems = codes(check_input(&update_with(None)).unwrap_err());
        assert_eq!(problems, vec![("smtp".to_owned(), "REQUIRED".to_owned())]);
        let mut off = update_with(None);
        off.enabled = false;
        assert!(check_input(&off).is_ok());
    }

    #[test]
    fn the_password_never_shows_in_debug_or_errors() {
        let input = update_with(Some(server()));
        assert!(!format!("{input:?}").contains("marker-password-7"));
        let mut bad = server();
        bad.port = 1;
        let error = check_input(&update_with(Some(bad))).unwrap_err();
        assert!(!format!("{error:?}").contains("marker-password-7"));
    }
}
