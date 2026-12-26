//! A person's own e-mail choices (card T-0173 S1, E3 / E4 / E5): the language of his mails (null =
//! the company's), INSTANT / DAILY / WEEKLY / OFF, and the optional kinds he muted. The kinds the
//! company marks mandatory (the approver's own queue) cannot be muted. Own row only; the gate is
//! `alerts.notification.read_own` (every default role). The in-app notice is never affected.

use access::Caller;
use db::{Database, TenantTx};
use kernel::{AppError, FieldError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::render::PersonMode;
use super::settings::company_keys;
use super::{EMAIL_KINDS, MailLanguage, email_kind};
use crate::{NOTIFICATION_READ_OWN, NotificationKind, query_failed};

/// How often the person gets mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmailMode {
    /// One mail a minute at most, grouping what is new.
    Instant,
    /// One digest a day at the company's hour (slice 3).
    Daily,
    /// One digest a week (slice 3).
    Weekly,
    /// No mail, except the mandatory kinds.
    Off,
}

impl EmailMode {
    pub const fn db_value(self) -> &'static str {
        match self {
            EmailMode::Instant => "INSTANT",
            EmailMode::Daily => "DAILY",
            EmailMode::Weekly => "WEEKLY",
            EmailMode::Off => "OFF",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        [
            EmailMode::Instant,
            EmailMode::Daily,
            EmailMode::Weekly,
            EmailMode::Off,
        ]
        .into_iter()
        .find(|mode| mode.db_value() == value)
    }

    pub const fn person_mode(self) -> PersonMode {
        match self {
            EmailMode::Instant => PersonMode::Instant,
            EmailMode::Daily => PersonMode::Daily,
            EmailMode::Weekly => PersonMode::Weekly,
            EmailMode::Off => PersonMode::Off,
        }
    }
}

/// One kind as the person's page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyEmailKind {
    pub kind: NotificationKind,
    /// Cannot be muted (the approver's own queue).
    pub mandatory: bool,
    /// The company sends this kind by e-mail.
    pub company_enabled: bool,
}

/// `GET /v1/me/email-preferences`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyEmailPreferences {
    /// null = the company's default language.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub language: Option<MailLanguage>,
    pub mode: EmailMode,
    pub muted_kinds: Vec<NotificationKind>,
    pub kinds: Vec<MyEmailKind>,
}

/// `PUT /v1/me/email-preferences`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct MyEmailPreferencesUpdate {
    /// null = the company's default language.
    #[serde(default)]
    pub language: Option<MailLanguage>,
    pub mode: EmailMode,
    /// Codes of optional e-mail kinds (a mandatory one → `muted_kinds[i]` MANDATORY_KIND, another
    /// code → UNKNOWN_KIND).
    pub muted_kinds: Vec<String>,
}

/// A member's stored choices; defaults when there is no row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPreferences {
    pub language: Option<MailLanguage>,
    pub mode: EmailMode,
    pub muted_kinds: Vec<NotificationKind>,
}

impl Default for StoredPreferences {
    fn default() -> Self {
        StoredPreferences {
            language: None,
            mode: EmailMode::Instant,
            muted_kinds: Vec::new(),
        }
    }
}

/// The choices of `membership_id` in the transaction's tenant (for jobs too).
pub async fn of_member(
    tx: &mut TenantTx,
    membership_id: Uuid,
) -> Result<StoredPreferences, AppError> {
    let row: Option<(Option<String>, String, Vec<String>)> = sqlx::query_as(
        "SELECT language, mode, muted_kinds FROM email_preferences \
         WHERE tenant_id = $1 AND membership_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read email preferences"))?;
    Ok(
        row.map_or_else(StoredPreferences::default, |(language, mode, muted)| {
            StoredPreferences {
                language: language.as_deref().and_then(MailLanguage::from_db),
                mode: EmailMode::from_db(&mode).unwrap_or(EmailMode::Instant),
                muted_kinds: muted
                    .iter()
                    .filter_map(|code| NotificationKind::from_db(code))
                    .collect(),
            }
        }),
    )
}

async fn view(tx: &mut TenantTx, membership_id: Uuid) -> Result<MyEmailPreferences, AppError> {
    let stored = of_member(tx, membership_id).await?;
    let company = company_keys(tx).await?;
    Ok(MyEmailPreferences {
        language: stored.language,
        mode: stored.mode,
        muted_kinds: stored.muted_kinds,
        kinds: EMAIL_KINDS
            .iter()
            .map(|(kind, mandatory)| MyEmailKind {
                kind: *kind,
                mandatory: *mandatory,
                company_enabled: company.kinds.contains(kind),
            })
            .collect(),
    })
}

/// The caller's own choices. Needs `alerts.notification.read_own`.
pub async fn get(database: &Database, caller: &Caller<'_>) -> Result<MyEmailPreferences, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.grants(&mut tx, NOTIFICATION_READ_OWN).await?;
    let preferences = view(&mut tx, caller.principal.membership_id).await?;
    tx.commit().await?;
    Ok(preferences)
}

fn check(input: &MyEmailPreferencesUpdate) -> Result<Vec<NotificationKind>, AppError> {
    let mut problems = Vec::new();
    let mut muted = Vec::new();
    for (index, code) in input.muted_kinds.iter().enumerate() {
        let field = format!("muted_kinds[{index}]");
        let kind = NotificationKind::from_db(code);
        match kind.and_then(|kind| email_kind(kind).map(|mandatory| (kind, mandatory))) {
            None => problems.push(FieldError {
                field,
                code: "UNKNOWN_KIND".to_owned(),
            }),
            Some((_, true)) => problems.push(FieldError {
                field,
                code: "MANDATORY_KIND".to_owned(),
            }),
            Some((kind, false)) if muted.contains(&kind) => problems.push(FieldError {
                field,
                code: "DUPLICATE".to_owned(),
            }),
            Some((kind, false)) => muted.push(kind),
        }
    }
    if problems.is_empty() {
        muted.sort_by_key(|kind| EMAIL_KINDS.iter().position(|(one, _)| one == kind));
        Ok(muted)
    } else {
        Err(AppError::validation(problems))
    }
}

/// Replaces the caller's own choices. Needs `alerts.notification.read_own`. Not audited: a
/// person's own notification choice, like marking a notice read.
pub async fn update(
    database: &Database,
    caller: &Caller<'_>,
    input: &MyEmailPreferencesUpdate,
) -> Result<MyEmailPreferences, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.grants(&mut tx, NOTIFICATION_READ_OWN).await?;
    let muted = check(input)?;
    let codes: Vec<&str> = muted.iter().map(|kind| kind.db_value()).collect();
    sqlx::query(
        "INSERT INTO email_preferences (tenant_id, membership_id, language, mode, muted_kinds) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant_id, membership_id) DO UPDATE SET \
         language = EXCLUDED.language, mode = EXCLUDED.mode, muted_kinds = EXCLUDED.muted_kinds",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(input.language.map(MailLanguage::db_value))
    .bind(input.mode.db_value())
    .bind(&codes)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("save email preferences"))?;
    let preferences = view(&mut tx, caller.principal.membership_id).await?;
    tx.commit().await?;
    Ok(preferences)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(muted: &[&str]) -> MyEmailPreferencesUpdate {
        MyEmailPreferencesUpdate {
            language: Some(MailLanguage::En),
            mode: EmailMode::Daily,
            muted_kinds: muted.iter().map(|code| (*code).to_owned()).collect(),
        }
    }

    #[test]
    fn optional_kinds_can_be_muted_mandatory_ones_cannot() {
        assert_eq!(
            check(&input(&["TASK_OVERDUE", "LETTER_READY"])).unwrap(),
            vec![NotificationKind::LetterReady, NotificationKind::TaskOverdue]
        );
        let error = check(&input(&[
            "APPROVAL_WAITING",
            "APPROVAL_REMINDER",
            "BANK_ACCOUNT_CHANGED",
            "NOPE",
            "LETTER_READY",
            "LETTER_READY",
        ]))
        .unwrap_err();
        let codes: Vec<(&str, &str)> = error
            .details
            .iter()
            .map(|d| (d.field.as_str(), d.code.as_str()))
            .collect();
        assert_eq!(
            codes,
            vec![
                ("muted_kinds[0]", "MANDATORY_KIND"),
                ("muted_kinds[1]", "MANDATORY_KIND"),
                ("muted_kinds[2]", "UNKNOWN_KIND"),
                ("muted_kinds[3]", "UNKNOWN_KIND"),
                ("muted_kinds[5]", "DUPLICATE"),
            ]
        );
    }

    #[test]
    fn modes_round_trip() {
        for mode in [
            EmailMode::Instant,
            EmailMode::Daily,
            EmailMode::Weekly,
            EmailMode::Off,
        ] {
            assert_eq!(EmailMode::from_db(mode.db_value()), Some(mode));
            assert_eq!(mode.person_mode().code(), mode.db_value());
        }
    }
}
