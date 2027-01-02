//! What the end-of-service settlement (`eos`) asks payroll when somebody adds to it by hand (T-0290 S-G): the items a run of his
//! pay group would take, and whether an open run has one of them for him too. No permission check: `eos` makes its own.

use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::entry_names::{self, EntryItem, EntryNameList};
use crate::entry_switches::EntrySwitches;
use crate::runs::EntryKind;
use crate::{invalid, query_failed};

/// An item as a settlement keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedItem {
    pub code: String,
    pub name_ar: String,
    /// `None`: no English name, show the Arabic one.
    pub name_en: Option<String>,
}

/// The pay group that pays `employee_id` in the month of `day`.
pub async fn pay_group_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    legal_entity_id: Uuid,
    day: NaiveDate,
) -> Result<Uuid, AppError> {
    let month = day.with_day(1).ok_or_else(AppError::internal)?;
    crate::pay_groups::employee_group_at(tx, employee_id, legal_entity_id, month).await
}

/// The names of `kind` that a run of `pay_group_id` offers, as [`entry_names::suggest`]. 400 `kind` NOT_ALLOWED (overtime), `q`
/// TOO_LONG.
pub async fn offered(
    tx: &mut TenantTx,
    kind: EntryKind,
    q: Option<&str>,
    pay_group_id: Uuid,
) -> Result<EntryNameList, AppError> {
    entry_names::offered(tx, kind, q, Some(pay_group_id)).await
}

/// The item `code` of `kind` as a run of `pay_group_id` takes it today. 400 `code` INVALID_VALUE, RESERVED_CODE, NOT_FOUND, or
/// NAME_STOPPED when it is switched off for the group.
pub async fn item(
    tx: &mut TenantTx,
    kind: EntryKind,
    code: &str,
    pay_group_id: Uuid,
) -> Result<NamedItem, AppError> {
    if kind == EntryKind::Overtime {
        return Err(invalid("kind", "NOT_ALLOWED"));
    }
    let code = code.trim();
    if code.is_empty() {
        return Err(invalid("code", "REQUIRED"));
    }
    let item =
        entry_names::item_of(kind, Some(code), None, None, false).map_err(AppError::validation)?;
    let EntryItem::Code(code) = item else {
        return Err(AppError::internal());
    };
    let switches = EntrySwitches::read(tx, Some(pay_group_id)).await?;
    if entry_names::is_remembered(&code) {
        return entry_names::find(tx, kind, &code, &switches)
            .await?
            .map(|(code, name_ar, name_en)| NamedItem {
                code,
                name_ar,
                name_en,
            })
            .ok_or_else(|| invalid("code", "NOT_FOUND"));
    }
    if !entry_names::listed(kind).contains(&code.as_str()) {
        return Err(invalid("code", "NOT_FOUND"));
    }
    entry_names::refuse_stopped_type(tx, kind, &code, &switches).await?;
    let (ar, en) = entry_names::label(&code).ok_or_else(|| invalid("code", "NOT_FOUND"))?;
    Ok(NamedItem {
        name_ar: ar.to_owned(),
        name_en: Some(en.to_owned()),
        code,
    })
}

/// Which of `items` (kind, code) stand for the employee in a run that is not locked yet: whoever adds them to the settlement too
/// would pay or take them twice. A skipped month and a trial run pay nobody.
pub async fn in_open_runs(
    tx: &mut TenantTx,
    employee_id: Uuid,
    items: &[(EntryKind, &str)],
) -> Result<bool, AppError> {
    if items.is_empty() {
        return Ok(false);
    }
    let kinds: Vec<&str> = items.iter().map(|(kind, _)| kind.db_value()).collect();
    let codes: Vec<&str> = items.iter().map(|(_, code)| *code).collect();
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_run_entries e \
             JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.id = e.run_id \
             JOIN UNNEST($3::text[], $4::text[]) AS i (kind, code) ON i.kind = e.kind AND i.code = e.code \
         WHERE e.tenant_id = $1 AND e.employee_id = $2 AND r.status NOT IN ('LOCKED', 'SKIPPED') AND NOT r.is_trial)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(kinds)
    .bind(codes)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the items of a settlement in open runs"))
}
