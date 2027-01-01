//! The company's own types of loan (T-0279 S4, migration 0130): two names, a description, on or off and the ways of payout;
//! add, change, delete.
//!
//! **The rule.** Every type follows one [`LoanKind`], chosen when it is made and never changed: a LOAN or an ADVANCE. The kind
//! decides the payslip line of the installments and whether the policy key `loans.advance_enabled` holds the type back. A
//! rename touches neither.
//!
//! **Ready types.** Every company has one per kind ([`ensure_ready`]). They can be renamed and switched off, not deleted.
//!
//! **Off.** Nobody can ask for it any more (409 [`TYPE_STOPPED`]). A request that was sent and a running loan go on.
//!
//! **Payout.** A new loan starts with the default way of its type and can change to another allowed one until it is paid
//! ([`crate::run_payout`]). A change of the type changes no loan that was asked for before.
//!
//! Rights: change as the loan policy (`loans.loan.manage` or `platform.settings.update`). Everybody who may ask for a loan or see
//! one reads the list. Every change is audited.

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tenancy::settings::{SettingGroup, SettingRights};
use uuid::Uuid;

use crate::loans::{Loan, LoanInput, LoanKind};
use crate::{
    LOAN_MANAGE, LOAN_READ, LOAN_REQUEST, LOAN_REQUEST_ON_BEHALF, Loans, conflict, field_error,
    invalid, query_failed,
};

pub const LOAN_TYPE_CREATED: Action = Action::new("loans.type.create");
pub const LOAN_TYPE_UPDATED: Action = Action::new("loans.type.update");
pub const LOAN_TYPE_DELETED: Action = Action::new("loans.type.delete");

/// 409 detail code of a request (field `loan_type_id`): the type is switched off.
pub const TYPE_STOPPED: &str = "TYPE_STOPPED";

const MAX_NAME: usize = 100;
const MAX_DESCRIPTION: usize = 500;

/// How the money of a loan reaches the employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanPayoutWay {
    /// With his next payroll run: an addition on the payslip, paid when the salary is (T-0279 S5).
    InRun,
    /// By hand outside the system, and recorded here.
    Outside,
}

impl LoanPayoutWay {
    pub(crate) const fn db_value(self) -> &'static str {
        match self {
            LoanPayoutWay::InRun => "IN_RUN",
            LoanPayoutWay::Outside => "OUTSIDE",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        [LoanPayoutWay::InRun, LoanPayoutWay::Outside]
            .into_iter()
            .find(|way| way.db_value() == value)
    }
}

/// The type of a loan, by the names it has today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanTypeRef {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanType {
    pub id: Uuid,
    /// The rule it follows; never changes. Sent as `kind` of a request.
    pub kind: LoanKind,
    /// Every company has it: it can be renamed and switched off, not deleted.
    pub ready: bool,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description: Option<String>,
    /// Since when it is off. Null: in use.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stopped_at: Option<Timestamp>,
    /// A request with it is taken: it is not off, and not an ADVANCE while `loans.advance_enabled` is off.
    pub offered: bool,
    /// The allowed ways, at least one: IN_RUN before OUTSIDE.
    pub payout_ways: Vec<LoanPayoutWay>,
    /// One of `payout_ways`: how a new loan of this type is paid out, until somebody changes it on the loan.
    pub default_payout: LoanPayoutWay,
    /// Sent back as `expected_version`.
    pub version: i32,
    /// The loans of this type, in every state. Null for a reader who may not read the loan settings.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub loan_count: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanTypeList {
    /// The ready ones (LOAN, ADVANCE), then the company's, oldest first.
    pub items: Vec<LoanType>,
    /// The caller may add, change and delete.
    pub may_change: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanTypeInput {
    /// The rule it follows, for good. Left out: LOAN.
    #[serde(default)]
    pub kind: Option<LoanKind>,
    /// 1–100 characters.
    pub name_ar: String,
    /// 1–100 characters.
    pub name_en: String,
    /// Up to 500 characters.
    #[serde(default)]
    pub description: Option<String>,
    /// Left out: IN_RUN only.
    #[serde(default)]
    pub payout_ways: Option<Vec<LoanPayoutWay>>,
    /// Left out: the only way, or IN_RUN when both are allowed.
    #[serde(default)]
    pub default_payout: Option<LoanPayoutWay>,
}

/// What changes; a field that is not sent stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanTypePatch {
    /// The `version` that was read.
    pub expected_version: i32,
    #[serde(default)]
    pub name_ar: Option<String>,
    #[serde(default)]
    pub name_en: Option<String>,
    /// An empty text removes it.
    #[serde(default)]
    pub description: Option<String>,
    /// true: switch it off; false: use it again.
    #[serde(default)]
    pub stopped: Option<bool>,
    #[serde(default)]
    pub payout_ways: Option<Vec<LoanPayoutWay>>,
    /// Needed when the default of today is no longer in `payout_ways`.
    #[serde(default)]
    pub default_payout: Option<LoanPayoutWay>,
}

/// The ready types of the transaction's company, the first time it uses loans: the rows of migration 0130.
pub(crate) async fn ensure_ready(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO loan_types (tenant_id, kind, is_ready, name_ar, name_en, pays_in_run, pays_outside, default_payout) \
         SELECT $1, k.kind, true, k.name_ar, k.name_en, false, true, 'OUTSIDE' \
         FROM (VALUES ('LOAN', 'سلفة', 'Loan'), ('ADVANCE', 'سلفة على الراتب', 'Salary advance')) \
              AS k (kind, name_ar, name_en) \
         WHERE NOT EXISTS (SELECT 1 FROM loan_types t WHERE t.tenant_id = $1 AND t.kind = k.kind AND t.is_ready) \
         ON CONFLICT (tenant_id, kind) WHERE is_ready DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write ready loan types"))?;
    Ok(())
}

/// The type a request is for, held until the transaction ends so that nobody deletes it meanwhile. Without `loan_type_id`:
/// the ready type of `kind`. 400 `loan_type_id` NOT_FOUND, `kind` OTHER_KIND (the type follows another rule); 409
/// `loan_type_id` [`TYPE_STOPPED`].
pub(crate) async fn chosen(tx: &mut TenantTx, input: &LoanInput) -> Result<Uuid, AppError> {
    ensure_ready(tx).await?;
    let found: Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT id, kind, stopped_at IS NOT NULL FROM loan_types \
         WHERE tenant_id = $1 AND CASE WHEN $2::uuid IS NULL THEN is_ready AND kind = $3 ELSE id = $2 END \
         FOR KEY SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.loan_type_id)
    .bind(input.kind.db_value())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the type of a request"))?;
    let (id, kind, stopped) = found.ok_or_else(|| invalid("loan_type_id", "NOT_FOUND"))?;
    if kind != input.kind.db_value() {
        return Err(invalid("kind", "OTHER_KIND"));
    }
    if stopped {
        return Err(conflict(
            "This type of loan is switched off.",
            "loan_type_id",
            TYPE_STOPPED,
        ));
    }
    Ok(id)
}

/// The type of each of `loans`, by the names it has now.
pub async fn of_loans(
    tx: &mut TenantTx,
    loans: &[Uuid],
) -> Result<HashMap<Uuid, LoanTypeRef>, AppError> {
    if loans.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT l.id, t.id, t.name_ar, t.name_en FROM loans l \
         JOIN loan_types t ON t.tenant_id = l.tenant_id AND t.id = l.loan_type_id \
         WHERE l.tenant_id = $1 AND l.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the types of loans"))?;
    Ok(rows
        .into_iter()
        .map(|(loan, id, name_ar, name_en)| {
            (
                loan,
                LoanTypeRef {
                    id,
                    name_ar,
                    name_en,
                },
            )
        })
        .collect())
}

/// Puts the type on `loans`, and the ways it allows.
pub(crate) async fn fill(tx: &mut TenantTx, loans: &mut [Loan]) -> Result<(), AppError> {
    let ids: Vec<Uuid> = loans.iter().map(|loan| loan.id).collect();
    let mut types = of_loans(tx, &ids).await?;
    let used: Vec<Uuid> = types.values().map(|one| one.id).collect();
    let ways: Vec<(Uuid, bool, bool)> = sqlx::query_as(
        "SELECT id, pays_in_run, pays_outside FROM loan_types WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&used)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payout ways of types"))?;
    for loan in loans {
        loan.loan_type = types.remove(&loan.id);
        let of_type = loan.loan_type.as_ref().map(|one| one.id);
        let allowed = ways.iter().find(|(id, ..)| Some(*id) == of_type);
        let (in_run, outside) = allowed.map_or((false, false), |way| (way.1, way.2));
        let allows = |way| match way {
            LoanPayoutWay::InRun => in_run,
            LoanPayoutWay::Outside => outside,
        };
        loan.payout_ways = [LoanPayoutWay::InRun, LoanPayoutWay::Outside]
            .into_iter()
            .filter(|way| allows(*way) || *way == loan.payout_way)
            .collect();
    }
    Ok(())
}

/// Everybody who may ask for a loan, see one or read the loan settings; 403 for the others.
pub async fn list(module: &Loans, caller: &Caller<'_>) -> Result<LoanTypeList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let rights = SettingRights::of(&mut tx, caller).await?;
    let reads_settings = rights.can_read(SettingGroup::Loans);
    if !reads_settings {
        refuse_outsider(&mut tx, caller).await?;
    }
    ensure_ready(&mut tx).await?;
    let mut items = read(&mut tx, None).await?;
    tx.commit().await?;
    if !reads_settings {
        for item in &mut items {
            item.loan_count = None;
        }
    }
    Ok(LoanTypeList {
        items,
        may_change: rights.can_change(SettingGroup::Loans),
    })
}

/// 400 `name_ar` / `name_en` REQUIRED, INVALID_VALUE, TOO_LONG; `description` INVALID_VALUE, TOO_LONG; `payout_ways` REQUIRED
/// (an empty list); `default_payout` NOT_ALLOWED (not one of the ways). 409 `name_ar` / `name_en` NAME_TAKEN (another type of the
/// company has it, maybe one that is off). Audited.
pub async fn create(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LoanTypeInput,
) -> Result<LoanType, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let wanted = Wanted::checked(
        &input.name_ar,
        &input.name_en,
        input.description.as_deref(),
        false,
        input
            .payout_ways
            .as_deref()
            .unwrap_or(&[LoanPayoutWay::InRun]),
        input.default_payout,
    )?;
    ensure_ready(&mut tx).await?;
    refuse_taken(&mut tx, &wanted, None).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO loan_types (tenant_id, kind, name_ar, name_en, description, pays_in_run, pays_outside, \
         default_payout, created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.kind.unwrap_or(LoanKind::Loan).db_value())
    .bind(&wanted.name_ar)
    .bind(&wanted.name_en)
    .bind(&wanted.description)
    .bind(wanted.ways.contains(&LoanPayoutWay::InRun))
    .bind(wanted.ways.contains(&LoanPayoutWay::Outside))
    .bind(wanted.default_payout.db_value())
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert loan type"))?;
    let created = one(&mut tx, id).await?;
    let change = (LOAN_TYPE_CREATED, None, Some(shown(&created)));
    record(&mut tx, caller, meta, id, change).await?;
    tx.commit().await?;
    Ok(created)
}

/// Changes no loan. 404 unknown type; 400 and 409 as [`create`]; 409 `expected_version` STALE_VERSION. Audited.
pub async fn update(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    patch: &LoanTypePatch,
) -> Result<LoanType, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let before = hold(&mut tx, id, patch.expected_version).await?;
    let ways = patch.payout_ways.as_deref().unwrap_or(&before.payout_ways);
    let wanted = Wanted::checked(
        patch.name_ar.as_deref().unwrap_or(&before.name_ar),
        patch.name_en.as_deref().unwrap_or(&before.name_en),
        patch
            .description
            .as_deref()
            .or(before.description.as_deref()),
        patch.stopped.unwrap_or(before.stopped_at.is_some()),
        ways,
        Some(patch.default_payout.unwrap_or(before.default_payout)),
    )?;
    if wanted == Wanted::of(&before) {
        return Ok(before);
    }
    refuse_taken(&mut tx, &wanted, Some(&before)).await?;
    sqlx::query(
        "UPDATE loan_types SET name_ar = $3, name_en = $4, description = $5, \
             stopped_at = CASE WHEN $6 THEN COALESCE(stopped_at, now()) END, \
             pays_in_run = $7, pays_outside = $8, default_payout = $9 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&wanted.name_ar)
    .bind(&wanted.name_en)
    .bind(&wanted.description)
    .bind(wanted.stopped)
    .bind(wanted.ways.contains(&LoanPayoutWay::InRun))
    .bind(wanted.ways.contains(&LoanPayoutWay::Outside))
    .bind(wanted.default_payout.db_value())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("write loan type"))?;
    let after = one(&mut tx, id).await?;
    let change = (LOAN_TYPE_UPDATED, Some(shown(&before)), Some(shown(&after)));
    record(&mut tx, caller, meta, id, change).await?;
    tx.commit().await?;
    Ok(after)
}

/// Deletes a type no loan ever had. 404 unknown type; 409 `loan_type_id` READY_TYPE or TYPE_USED (switch it off instead),
/// `expected_version` STALE_VERSION. Audited.
pub async fn delete(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = begin_change(module, caller).await?;
    let before = hold(&mut tx, id, expected_version).await?;
    if before.ready {
        return Err(conflict(
            "Every company has this type. Switch it off instead.",
            "loan_type_id",
            "READY_TYPE",
        ));
    }
    if before.loan_count != Some(0) {
        return Err(used());
    }
    sqlx::query("DELETE FROM loan_types WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            // The database's own word on it: a request took the type meanwhile.
            let held = error
                .as_database_error()
                .is_some_and(|e| e.code().as_deref() == Some("23503"));
            if held {
                used()
            } else {
                query_failed("delete loan type")(error)
            }
        })?;
    let change = (LOAN_TYPE_DELETED, Some(shown(&before)), None);
    record(&mut tx, caller, meta, id, change).await?;
    tx.commit().await?;
    Ok(())
}

// --- rights --------------------------------------------------------------------------------------

async fn refuse_outsider(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<(), AppError> {
    for permission in [LOAN_REQUEST, LOAN_REQUEST_ON_BEHALF] {
        let grants = caller
            .access
            .grants(tx, &caller.principal, permission)
            .await?;
        if !grants.is_empty() {
            return Ok(());
        }
    }
    caller.grants(tx, LOAN_READ).await.map(|_| ())
}

/// The right of the loan policy; one change of the list at a time, so that no name is given twice.
async fn begin_change(module: &Loans, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let rights = SettingRights::of(&mut tx, caller).await?;
    if !rights.can_change(SettingGroup::Loans) {
        caller.require(&mut tx, LOAN_MANAGE).await?;
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('loans.types:' || $1::text, 0))")
        .bind(tx.tenant().tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock loan types"))?;
    Ok(tx)
}

// --- checks --------------------------------------------------------------------------------------

/// A type as it is to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    name_ar: String,
    name_en: String,
    description: Option<String>,
    stopped: bool,
    ways: Vec<LoanPayoutWay>,
    default_payout: LoanPayoutWay,
}

impl Wanted {
    fn of(item: &LoanType) -> Self {
        Wanted {
            name_ar: item.name_ar.clone(),
            name_en: item.name_en.clone(),
            description: item.description.clone(),
            stopped: item.stopped_at.is_some(),
            ways: item.payout_ways.clone(),
            default_payout: item.default_payout,
        }
    }

    fn checked(
        name_ar: &str,
        name_en: &str,
        description: Option<&str>,
        stopped: bool,
        ways: &[LoanPayoutWay],
        default_payout: Option<LoanPayoutWay>,
    ) -> Result<Self, AppError> {
        let mut problems = Vec::new();
        let (name_ar, name_en) = (one_space(name_ar), one_space(name_en));
        for (field, name) in [("name_ar", &name_ar), ("name_en", &name_en)] {
            let problem = if name.is_empty() {
                Some("REQUIRED")
            } else if name.chars().count() > MAX_NAME {
                Some("TOO_LONG")
            } else if name.chars().any(char::is_control) || !name.chars().any(char::is_alphanumeric)
            {
                Some("INVALID_VALUE")
            } else {
                None
            };
            problems.extend(problem.map(|code| field_error(field, code)));
        }
        let description = description.map(str::trim).filter(|text| !text.is_empty());
        if let Some(text) = description {
            if text.chars().count() > MAX_DESCRIPTION {
                problems.push(field_error("description", "TOO_LONG"));
            } else if text.contains('\0') {
                // PostgreSQL stores no NUL character.
                problems.push(field_error("description", "INVALID_VALUE"));
            }
        }
        let chosen = chosen_ways(ways, default_payout).map_err(|problem| {
            problems.push(match problem {
                WayProblem::DefaultNotAllowed => field_error("default_payout", "NOT_ALLOWED"),
                WayProblem::NoWay => field_error("payout_ways", "REQUIRED"),
            });
        });
        match chosen {
            Ok((ways, default_payout)) if problems.is_empty() => Ok(Wanted {
                name_ar,
                name_en,
                description: description.map(str::to_owned),
                stopped,
                ways,
                default_payout,
            }),
            _ => Err(AppError::validation(problems)),
        }
    }
}

/// What is wrong with the payment ways somebody chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WayProblem {
    NoWay,
    /// The default is not one of the ways.
    DefaultNotAllowed,
}

/// The ways in their order, each once, and the default: the first way when none is named. One rule for the types of loans and
/// for the additions of payroll (T-0280).
pub fn chosen_ways<W: Copy + Ord>(
    ways: &[W],
    default: Option<W>,
) -> Result<(Vec<W>, W), WayProblem> {
    let mut ways = ways.to_vec();
    ways.sort_unstable();
    ways.dedup();
    let first = *ways.first().ok_or(WayProblem::NoWay)?;
    let default = default.unwrap_or(first);
    if ways.contains(&default) {
        Ok((ways, default))
    } else {
        Err(WayProblem::DefaultNotAllowed)
    }
}

fn one_space(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 409 NAME_TAKEN for each name another type has, whatever its letter case. A name that `own` keeps is not asked about.
async fn refuse_taken(
    tx: &mut TenantTx,
    wanted: &Wanted,
    own: Option<&LoanType>,
) -> Result<(), AppError> {
    let others = read(tx, None).await?;
    let others: Vec<&LoanType> = others
        .iter()
        .filter(|item| own.is_none_or(|own| own.id != item.id))
        .collect();
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let mut details = Vec::new();
    let kept_ar = own.is_some_and(|own| own.name_ar == wanted.name_ar);
    if !kept_ar && others.iter().any(|o| same(&o.name_ar, &wanted.name_ar)) {
        details.push(field_error("name_ar", "NAME_TAKEN"));
    }
    let kept_en = own.is_some_and(|own| own.name_en == wanted.name_en);
    if !kept_en && others.iter().any(|o| same(&o.name_en, &wanted.name_en)) {
        details.push(field_error("name_en", "NAME_TAKEN"));
    }
    if details.is_empty() {
        return Ok(());
    }
    Err(AppError {
        code: kernel::ErrorCode::Conflict,
        message: "Another type of loan has this name; it may be switched off.".to_owned(),
        details,
    })
}

fn used() -> AppError {
    conflict(
        "A loan has this type. Switch it off instead of deleting it.",
        "loan_type_id",
        "TYPE_USED",
    )
}

// --- audit ---------------------------------------------------------------------------------------

fn shown(item: &LoanType) -> Value {
    json!({
        "kind": item.kind, "name_ar": item.name_ar, "name_en": item.name_en, "description": item.description,
        "stopped": item.stopped_at.is_some(), "payout_ways": item.payout_ways, "default_payout": item.default_payout,
    })
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    (action, before, after): (Action, Option<Value>, Option<Value>),
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "loan_type",
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

// --- reading -------------------------------------------------------------------------------------

/// The type as it stands, held until this transaction ends: nobody asks for a loan of it meanwhile.
async fn hold(tx: &mut TenantTx, id: Uuid, expected_version: i32) -> Result<LoanType, AppError> {
    sqlx::query("SELECT 1 FROM loan_types WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("hold loan type"))?;
    let item = one(tx, id).await?;
    if item.version != expected_version {
        return Err(conflict(
            "Somebody else changed this type. Read it again.",
            "expected_version",
            "STALE_VERSION",
        ));
    }
    Ok(item)
}

async fn one(tx: &mut TenantTx, id: Uuid) -> Result<LoanType, AppError> {
    read(tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

#[derive(sqlx::FromRow)]
struct TypeRow {
    id: Uuid,
    kind: String,
    is_ready: bool,
    name_ar: String,
    name_en: String,
    description: Option<String>,
    stopped_at: Option<DateTime<Utc>>,
    pays_in_run: bool,
    pays_outside: bool,
    default_payout: String,
    version: i32,
    loan_count: i64,
}

async fn read(tx: &mut TenantTx, id: Option<Uuid>) -> Result<Vec<LoanType>, AppError> {
    let rows: Vec<TypeRow> = sqlx::query_as(
        "SELECT t.id, t.kind, t.is_ready, t.name_ar, t.name_en, t.description, t.stopped_at, t.pays_in_run, \
                t.pays_outside, t.default_payout, t.version, \
                (SELECT count(*) FROM loans l WHERE l.tenant_id = t.tenant_id AND l.loan_type_id = t.id) AS loan_count \
         FROM loan_types t WHERE t.tenant_id = $1 AND ($2::uuid IS NULL OR t.id = $2) \
         ORDER BY t.is_ready DESC, CASE WHEN t.is_ready THEN t.kind END DESC, t.created_at, t.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list loan types"))?;
    let advances = tenancy::settings::loan_policy(tx).await?.advance_enabled;
    rows.into_iter()
        .map(|row| {
            let kind = LoanKind::from_db(&row.kind).ok_or_else(AppError::internal)?;
            let mut payout_ways = Vec::new();
            if row.pays_in_run {
                payout_ways.push(LoanPayoutWay::InRun);
            }
            if row.pays_outside {
                payout_ways.push(LoanPayoutWay::Outside);
            }
            Ok(LoanType {
                id: row.id,
                kind,
                ready: row.is_ready,
                name_ar: row.name_ar,
                name_en: row.name_en,
                description: row.description,
                offered: row.stopped_at.is_none() && (kind == LoanKind::Loan || advances),
                stopped_at: row.stopped_at.map(Timestamp::from_datetime),
                payout_ways,
                default_payout: LoanPayoutWay::from_db(&row.default_payout)
                    .ok_or_else(AppError::internal)?,
                version: row.version,
                loan_count: Some(row.loan_count),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use LoanPayoutWay::{InRun, Outside};

    fn checked(
        name_ar: &str,
        name_en: &str,
        ways: &[LoanPayoutWay],
        default: Option<LoanPayoutWay>,
    ) -> Result<Wanted, Vec<(String, String)>> {
        Wanted::checked(name_ar, name_en, None, false, ways, default).map_err(|error| {
            let details = error.details.into_iter();
            details.map(|one| (one.field, one.code)).collect()
        })
    }

    fn refusal(field: &str, code: &str) -> Vec<(String, String)> {
        vec![(field.to_owned(), code.to_owned())]
    }

    #[test]
    fn the_default_is_always_one_of_the_ways() {
        let both = checked("سلفة", "Loan", &[Outside, InRun, InRun], None).unwrap();
        assert_eq!(
            (both.ways, both.default_payout),
            (vec![InRun, Outside], InRun)
        );
        let by_hand = checked("سلفة", "Loan", &[Outside], None).unwrap();
        assert_eq!(by_hand.default_payout, Outside);
        for (ways, default, field, code) in [
            (&[][..], None, "payout_ways", "REQUIRED"),
            (&[], Some(InRun), "payout_ways", "REQUIRED"),
            (&[InRun], Some(Outside), "default_payout", "NOT_ALLOWED"),
        ] {
            assert_eq!(
                checked("سلفة", "Loan", ways, default),
                Err(refusal(field, code))
            );
        }
    }

    #[test]
    fn both_names_are_needed() {
        let long = "x".repeat(101);
        for (ar, en, field, code) in [
            (" ", "Loan", "name_ar", "REQUIRED"),
            ("سلفة", "", "name_en", "REQUIRED"),
            ("سلفة", "...", "name_en", "INVALID_VALUE"),
            ("سل\u{7}فة", "Loan", "name_ar", "INVALID_VALUE"),
            ("سلفة", long.as_str(), "name_en", "TOO_LONG"),
        ] {
            assert_eq!(checked(ar, en, &[InRun], None), Err(refusal(field, code)));
        }
        let spaced = checked("  سلفة   سيارة ", "Car  loan", &[InRun], None).unwrap();
        assert_eq!(
            (spaced.name_ar.as_str(), spaced.name_en.as_str()),
            ("سلفة سيارة", "Car loan")
        );
    }
}
