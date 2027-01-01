//! Special cases of one employee (spec 07 §6, card T-0144): exempt from punching (days not judged,
//! R-WH-10) and Ramadan reduced hours (the pattern's Ramadan times inside the company's Ramadan
//! dates, R-WH-02 — no religion field, pdpl-checklist §7.1). Permission `time.exemption.manage` on the
//! employee; a change that touches a day before today also needs `time.roster.change_past` and is
//! refused inside a locked payroll month (D4). Audited (the free-text reason never is).

use access::Caller;
use audit::{Action, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::roster::{guard_past, refuse_locked_days};
use crate::sheet::{Affected, refuse_confirmed_days};
use crate::{
    ATTENDANCE_READ, Attendance, EXEMPTION_MANAGE, employee_target, field_error, query_failed,
    require_on_employee,
};

pub const RULE_CREATE: Action = Action::new("time.employee_rule.create");
pub const RULE_UPDATE: Action = Action::new("time.employee_rule.update");
pub const RULE_DELETE: Action = Action::new("time.employee_rule.delete");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = EmployeeRuleReason))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleReason {
    Senior,
    Field,
    Arrangement,
    Other,
}

impl RuleReason {
    pub const fn db_value(self) -> &'static str {
        match self {
            RuleReason::Senior => "SENIOR",
            RuleReason::Field => "FIELD",
            RuleReason::Arrangement => "ARRANGEMENT",
            RuleReason::Other => "OTHER",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "SENIOR" => Some(RuleReason::Senior),
            "FIELD" => Some(RuleReason::Field),
            "ARRANGEMENT" => Some(RuleReason::Arrangement),
            "OTHER" => Some(RuleReason::Other),
            _ => None,
        }
    }
}

/// A special case of one employee over a date range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRule {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// Days are not judged (no late / absent / overtime).
    pub punch_exempt: bool,
    /// The pattern's Ramadan times apply inside the company's Ramadan dates.
    pub ramadan_reduced: bool,
    pub effective_from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
    pub reason_code: RuleReason,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRuleList {
    pub items: Vec<EmployeeRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeRuleInput {
    pub employee_id: Uuid,
    pub punch_exempt: bool,
    /// At least one of the two is true.
    pub ramadan_reduced: bool,
    pub effective_from: CivilDate,
    pub effective_to: Option<CivilDate>,
    pub reason_code: RuleReason,
    /// 0–200 characters; no health or religious reasons.
    pub reason_text: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeRuleDetails {
    pub punch_exempt: bool,
    pub ramadan_reduced: bool,
    pub effective_from: CivilDate,
    pub effective_to: Option<CivilDate>,
    pub reason_code: RuleReason,
    pub reason_text: Option<String>,
}

impl EmployeeRuleInput {
    fn details(&self) -> EmployeeRuleDetails {
        EmployeeRuleDetails {
            punch_exempt: self.punch_exempt,
            ramadan_reduced: self.ramadan_reduced,
            effective_from: self.effective_from,
            effective_to: self.effective_to,
            reason_code: self.reason_code,
            reason_text: self.reason_text.clone(),
        }
    }
}

fn check(details: &EmployeeRuleDetails) -> Result<Option<String>, AppError> {
    let mut problems = Vec::new();
    if !details.punch_exempt && !details.ramadan_reduced {
        problems.push(field_error("punch_exempt", "NOTHING_SET"));
    }
    if details
        .effective_to
        .is_some_and(|to| to.as_naive() < details.effective_from.as_naive())
    {
        problems.push(field_error("effective_to", "BEFORE_EFFECTIVE_FROM"));
    }
    let text = details
        .reason_text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    if text.as_ref().is_some_and(|t| t.chars().count() > 200) {
        problems.push(field_error("reason_text", "TOO_LONG"));
    }
    if problems.is_empty() {
        Ok(text)
    } else {
        Err(AppError::validation(problems))
    }
}

macro_rules! rule_columns {
    () => {
        "id, employee_id, punch_exempt, ramadan_reduced, effective_from, effective_to, reason_code, reason_text"
    };
}

type RuleTuple = (
    Uuid,
    Uuid,
    bool,
    bool,
    NaiveDate,
    Option<NaiveDate>,
    String,
    Option<String>,
);

fn to_rule(t: RuleTuple) -> Result<EmployeeRule, AppError> {
    let (id, employee_id, punch_exempt, ramadan_reduced, from, to, reason, text) = t;
    Ok(EmployeeRule {
        id,
        employee_id,
        punch_exempt,
        ramadan_reduced,
        effective_from: CivilDate::from_naive(from),
        effective_to: to.map(CivilDate::from_naive),
        reason_code: RuleReason::from_db(&reason).ok_or_else(AppError::internal)?,
        reason_text: text,
    })
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<EmployeeRule>, AppError> {
    let row: Option<RuleTuple> = sqlx::query_as(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM time_employee_rules WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read employee rule"))?;
    row.map(to_rule).transpose()
}

/// Needs `time.attendance.read`; only employees inside the caller's reach.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<EmployeeRuleList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let rows: Vec<RuleTuple> = sqlx::query_as(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM time_employee_rules WHERE tenant_id = $1 AND ($2::uuid IS NULL OR employee_id = $2) \
         ORDER BY effective_from DESC, id LIMIT 1000"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list employee rules"))?;
    let mut items = Vec::new();
    let mut seen: std::collections::HashMap<Uuid, bool> = std::collections::HashMap::new();
    for row in rows {
        let rule = to_rule(row)?;
        let covered = match seen.get(&rule.employee_id) {
            Some(covered) => *covered,
            None => {
                let covered = grants.has_all()
                    || match employee_target(&mut tx, rule.employee_id).await? {
                        Some((_, target)) => grants.covers(&caller.principal, &target),
                        None => false,
                    };
                seen.insert(rule.employee_id, covered);
                covered
            }
        };
        if covered {
            items.push(rule);
        }
    }
    tx.commit().await?;
    Ok(EmployeeRuleList { items })
}

/// The days a change judges by another rule, for past days and the confirmed sheets (T-0149, T-0289): when only the end
/// moves, the days between the old and the new end; none when only the reason changes. `None` as the last day = open.
fn changed_days(
    old: Option<&EmployeeRule>,
    new: Option<&EmployeeRuleDetails>,
) -> Option<(NaiveDate, Option<NaiveDate>)> {
    let old = old.map(|r| {
        (
            (r.punch_exempt, r.ramadan_reduced, r.effective_from),
            r.effective_to.map(|to| to.as_naive()),
        )
    });
    let new = new.map(|r| {
        (
            (r.punch_exempt, r.ramadan_reduced, r.effective_from),
            r.effective_to.map(|to| to.as_naive()),
        )
    });
    let later = |a: Option<NaiveDate>, b: Option<NaiveDate>| Some(a?.max(b?));
    match (old, new) {
        (Some((a, old_to)), Some((b, new_to))) if a == b => {
            let first = match (old_to, new_to) {
                (Some(x), Some(y)) if x != y => x.min(y),
                (Some(x), None) | (None, Some(x)) => x,
                _ => return None,
            };
            Some((first.succ_opt()?, later(old_to, new_to)))
        }
        (Some((a, old_to)), Some((b, new_to))) => {
            Some((a.2.as_naive().min(b.2.as_naive()), later(old_to, new_to)))
        }
        (Some((rule, to)), None) | (None, Some((rule, to))) => Some((rule.2.as_naive(), to)),
        (None, None) => None,
    }
}

/// The days that change may change: the right and the locked months of past days ([`guard_past`]), then the confirmed sheets.
///
/// A rule that began before today is also asked about the locked months from today on (q1027-1): a month is locked before it is
/// over, and then its last days stay judged as they were paid. A new rule, and one that begins today or later, is not: an
/// exemption from today on is ordinary in such a month, and so is taking it back.
async fn guard_changed(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    facts: &EmployeeFacts,
    old: Option<&EmployeeRule>,
    new: Option<&EmployeeRuleDetails>,
) -> Result<(), AppError> {
    let Some((from, to)) = changed_days(old, new) else {
        return Ok(());
    };
    let him = std::slice::from_ref(facts);
    guard_past(module, tx, caller, him, from).await?;
    let today = module.today();
    if old.is_some_and(|rule| rule.effective_from.as_naive() < today) {
        // Open ends: no month is locked after this day.
        let last = to.or_else(|| NaiveDate::from_ymd_opt(9999, 12, 31));
        let last = last.ok_or_else(AppError::internal)?;
        if last >= today {
            refuse_locked_days(module, tx, him, from.max(today), last).await?;
        }
    }
    refuse_confirmed_days(tx, Affected::Employees(him), from, to).await
}

/// Needs `time.exemption.manage` on the employee. Audited.
pub async fn create(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &EmployeeRuleInput,
) -> Result<EmployeeRule, AppError> {
    let details = input.details();
    let text = check(&details)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let facts = require_on_employee(&mut tx, caller, EXEMPTION_MANAGE, input.employee_id).await?;
    guard_changed(module, &mut tx, caller, &facts, None, Some(&details)).await?;
    let row: RuleTuple = sqlx::query_as(concat!(
        "INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, ramadan_reduced, effective_from, \
         effective_to, reason_code, reason_text) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING ",
        rule_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(details.punch_exempt)
    .bind(details.ramadan_reduced)
    .bind(details.effective_from.as_naive())
    .bind(details.effective_to.map(|d| d.as_naive()))
    .bind(details.reason_code.db_value())
    .bind(text)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert employee rule"))?;
    let created = to_rule(row)?;
    audit_rule(
        &mut tx,
        caller,
        meta,
        RULE_CREATE,
        &created,
        None,
        Some(audit_of(&created)),
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `time.exemption.manage` on the employee. Audited.
pub async fn update(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    details: &EmployeeRuleDetails,
) -> Result<EmployeeRule, AppError> {
    let text = check(details)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, EXEMPTION_MANAGE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let facts = require_on_employee(&mut tx, caller, EXEMPTION_MANAGE, before.employee_id).await?;
    guard_changed(
        module,
        &mut tx,
        caller,
        &facts,
        Some(&before),
        Some(details),
    )
    .await?;
    let row: RuleTuple = sqlx::query_as(concat!(
        "UPDATE time_employee_rules SET punch_exempt = $3, ramadan_reduced = $4, effective_from = $5, \
         effective_to = $6, reason_code = $7, reason_text = $8 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        rule_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(details.punch_exempt)
    .bind(details.ramadan_reduced)
    .bind(details.effective_from.as_naive())
    .bind(details.effective_to.map(|d| d.as_naive()))
    .bind(details.reason_code.db_value())
    .bind(text)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("update employee rule"))?;
    let updated = to_rule(row)?;
    audit_rule(
        &mut tx,
        caller,
        meta,
        RULE_UPDATE,
        &updated,
        Some(audit_of(&before)),
        Some(audit_of(&updated)),
    )
    .await?;
    tx.commit().await?;
    Ok(updated)
}

/// Needs `time.exemption.manage` on the employee. Audited.
pub async fn delete(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, EXEMPTION_MANAGE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let facts = require_on_employee(&mut tx, caller, EXEMPTION_MANAGE, before.employee_id).await?;
    guard_changed(module, &mut tx, caller, &facts, Some(&before), None).await?;
    sqlx::query("DELETE FROM time_employee_rules WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete employee rule"))?;
    audit_rule(
        &mut tx,
        caller,
        meta,
        RULE_DELETE,
        &before,
        Some(audit_of(&before)),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Never the free-text reason.
fn audit_of(rule: &EmployeeRule) -> Value {
    json!({
        "employee_id": rule.employee_id, "punch_exempt": rule.punch_exempt,
        "ramadan_reduced": rule.ramadan_reduced, "effective_from": rule.effective_from,
        "effective_to": rule.effective_to, "reason_code": rule.reason_code,
    })
}

async fn audit_rule(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    rule: &EmployeeRule,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &audit::Actor::from_principal(&caller.principal),
        meta,
        audit::AuditEvent {
            action,
            entity_type: "time_employee_rule",
            entity_id: Some(rule.id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn details(from: NaiveDate, to: Option<NaiveDate>) -> EmployeeRuleDetails {
        EmployeeRuleDetails {
            punch_exempt: true,
            ramadan_reduced: false,
            effective_from: CivilDate::from_naive(from),
            effective_to: to.map(CivilDate::from_naive),
            reason_code: RuleReason::Field,
            reason_text: None,
        }
    }

    fn rule(from: NaiveDate, to: Option<NaiveDate>) -> EmployeeRule {
        let details = details(from, to);
        EmployeeRule {
            id: Uuid::from_u128(1),
            employee_id: Uuid::from_u128(2),
            punch_exempt: details.punch_exempt,
            ramadan_reduced: details.ramadan_reduced,
            effective_from: details.effective_from,
            effective_to: details.effective_to,
            reason_code: details.reason_code,
            reason_text: details.reason_text,
        }
    }

    /// T-0289: what is asked about the past and the confirmed sheets is asked about these days only.
    #[test]
    fn only_the_days_judged_by_another_rule_change() {
        let (start, june, july) = (day(1, 5), day(6, 10), day(7, 1));
        let changed = |old_to, new_to| {
            changed_days(Some(&rule(start, old_to)), Some(&details(start, new_to)))
        };
        // It ends: from the day after the new end on.
        assert_eq!(changed(None, Some(june)), Some((day(6, 11), None)));
        assert_eq!(
            changed(Some(july), Some(june)),
            Some((day(6, 11), Some(july)))
        );
        // It goes on longer: from the day after the old end on.
        assert_eq!(
            changed(Some(june), Some(july)),
            Some((day(6, 11), Some(july)))
        );
        assert_eq!(changed(Some(june), None), Some((day(6, 11), None)));
        // Only the reason.
        assert_eq!(changed(Some(june), Some(june)), None);
        assert_eq!(changed(None, None), None);
        // Another kind or another start: every day of both.
        let other = EmployeeRuleDetails {
            ramadan_reduced: true,
            ..details(start, Some(june))
        };
        let whole = Some((start, Some(july)));
        assert_eq!(
            changed_days(Some(&rule(start, Some(july))), Some(&other)),
            whole
        );
        let later = details(day(3, 1), Some(june));
        assert_eq!(
            changed_days(Some(&rule(start, Some(july))), Some(&later)),
            whole
        );
        // A new rule and a deleted one.
        assert_eq!(
            changed_days(None, Some(&later)),
            Some((day(3, 1), Some(june)))
        );
        assert_eq!(
            changed_days(Some(&rule(start, None)), None),
            Some((start, None))
        );
    }
}
