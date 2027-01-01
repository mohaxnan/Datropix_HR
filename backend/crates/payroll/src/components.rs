//! The pay of an employee (card T-0121 D1): the contract's components (basic salary, housing,
//! other allowances — read from people, changed there) plus recurring components kept by payroll
//! (transport, food, phone, …), each with a monthly amount and validity dates. A recurring component
//! counts in a month when it is valid on the employee's LAST paid day of that month (so a change in
//! the middle of a month never counts twice; D4).

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::entry_names::{is_remembered, is_reserved_code, is_reserved_name, match_key};
use crate::payslips::PayComponentName;
use crate::{
    COMPONENT_MANAGE, Payroll, RUN_READ, conflict, field_error, invalid, is_code, query_failed,
};

pub const COMPONENT_CREATED: Action = Action::new("payroll.component.create");
pub const COMPONENT_DELETED: Action = Action::new("payroll.component.delete");
/// Highest monthly amount of one component: 1 000 000 000 SAR.
pub(crate) const MAX_AMOUNT: i64 = 100_000_000_000;
/// An allowance every company finds ready in its list (T-0280 S2). Its row is written when somebody has it, or when the
/// company changes something about it. The names stand in the trigger function of 0134 too.
pub(crate) struct ReadyAllowance {
    pub code: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
    /// What it is for, until the company writes its own description.
    pub about_ar: &'static str,
    pub about_en: &'static str,
    /// With the salary and housing on the page; else with the other allowances.
    pub fixed: bool,
    /// Off until the company switches it on. Every company from before S3c has a row, switched on (0134).
    pub starts_off: bool,
    /// The Arabic names it had in earlier releases: whoever types one means this allowance.
    older_names: &'static [&'static str],
    /// Codes that companies gave the same allowance themselves, before it was ready (also with `_ALLOWANCE` behind).
    own_codes: &'static [&'static str],
}

const fn ready(
    code: &'static str,
    (name_ar, name_en): (&'static str, &'static str),
    (about_ar, about_en): (&'static str, &'static str),
) -> ReadyAllowance {
    ReadyAllowance {
        code,
        name_ar,
        name_en,
        about_ar,
        about_en,
        fixed: false,
        starts_off: false,
        older_names: &[],
        own_codes: &[],
    }
}

/// The codes of the last five (S3b) are ones no company can have: a code was made from a name or sent by hand until S3a, so
/// FOOD or PHONE may stand for an item of a company, which stays its own.
pub(crate) const READY_ALLOWANCES: [ReadyAllowance; 7] = [
    ReadyAllowance {
        fixed: true,
        older_names: &["بدل النقل"],
        ..ready(
            "TRANSPORT",
            ("بدل مواصلات", "Transportation"),
            (
                "مبلغ شهري لتنقل الموظف بين السكن والعمل",
                "A monthly amount for the way between home and work",
            ),
        )
    },
    // Not COMMISSION: that is the ready addition of one month.
    ReadyAllowance {
        fixed: true,
        starts_off: true,
        ..ready(
            "COMMISSION_ALLOWANCE",
            ("عمولة", "Commission"),
            (
                "عمولة ثابتة تُصرف كل شهر. العمولة التي تتغير من شهر لآخر تُدخل في المسير",
                "A fixed commission paid every month. One that changes from month to month is entered in the run",
            ),
        )
    },
    ReadyAllowance {
        own_codes: &["REMOTE_WORK"],
        ..ready(
            "PAY_READY_REMOTE_WORK",
            ("بدل العمل عن بعد", "Remote work allowance"),
            (
                "مبلغ شهري لتكاليف العمل من خارج مقر العمل",
                "A monthly amount for the costs of working away from the workplace",
            ),
        )
    },
    ReadyAllowance {
        own_codes: &["PHONE", "MOBILE"],
        ..ready(
            "PAY_READY_MOBILE",
            ("بدل الهاتف", "Mobile allowance"),
            (
                "مبلغ شهري للمكالمات والإنترنت لأغراض العمل",
                "A monthly amount for calls and data used for work",
            ),
        )
    },
    ReadyAllowance {
        own_codes: &["FOOD"],
        ..ready(
            "PAY_READY_FOOD",
            ("بدل الطعام", "Food allowance"),
            ("مبلغ شهري للوجبات", "A monthly amount for meals"),
        )
    },
    ReadyAllowance {
        own_codes: &["EDUCATION", "EDUCATIONAL"],
        ..ready(
            "PAY_READY_EDUCATION",
            ("بدل التعليم", "Education allowance"),
            (
                "مبلغ شهري لتعليم الموظف أو أبنائه",
                "A monthly amount for the education of the employee or the children",
            ),
        )
    },
    ReadyAllowance {
        own_codes: &["COST_OF_LIVING"],
        ..ready(
            "PAY_READY_COST_OF_LIVING",
            ("بدل غلاء المعيشة", "Cost of living allowance"),
            (
                "مبلغ شهري لمواجهة ارتفاع تكاليف المعيشة",
                "A monthly amount for higher living costs",
            ),
        )
    },
];

/// What housing is for, as [`ReadyAllowance::about_ar`].
pub(crate) const ABOUT_HOUSING: (&str, &str) = (
    "بدل السكن المنصوص عليه في عقد الموظف، ومبلغه من العقد",
    "The housing allowance of the employee's contract; the amount comes from the contract",
);

/// The ready allowance with this code.
pub(crate) fn ready_allowance(code: &str) -> Option<&'static ReadyAllowance> {
    READY_ALLOWANCES.iter().find(|ready| ready.code == code)
}

impl ReadyAllowance {
    /// `name_ar` is its name, in any spelling, today's or an older one.
    pub(crate) fn is_called(&self, name_ar: &str) -> bool {
        let key = allowance_key(name_ar);
        std::iter::once(&self.name_ar)
            .chain(self.older_names)
            .any(|name| allowance_key(name) == key)
    }

    /// The company has the same allowance as an item of its own, by name or by code: then it is not offered this one.
    pub(crate) fn is_own_item(&self, code: &str, name_ar: &str) -> bool {
        code != self.code
            && (self.is_called(name_ar)
                || self
                    .own_codes
                    .contains(&code.strip_suffix("_ALLOWANCE").unwrap_or(code)))
    }
}
/// 409 detail code (field `code`): the sent code is an allowance with another name than the sent one.
pub(crate) const CODE_HAS_OTHER_NAME: &str = "CODE_HAS_OTHER_NAME";
/// 400 detail code (field `code`): the company has no allowance with the sent code. New codes are given by the server.
pub(crate) const UNKNOWN_CODE: &str = "UNKNOWN_CODE";
/// The code or the name belongs to an allowance the company switched off (T-0280 S2).
pub(crate) const NAME_STOPPED: &str = "NAME_STOPPED";

/// The employees' allowances with the names of the company's list.
macro_rules! components_from {
    () => {
        "SELECT c.id, c.employee_id, c.code, a.name_ar, COALESCE(a.name_en, a.name_ar) AS name_en, c.amount, \
                c.effective_from, c.effective_to, c.created_at \
         FROM payroll_pay_components c \
         JOIN payroll_allowances a ON a.tenant_id = c.tenant_id AND a.code = c.code WHERE c.tenant_id = $1"
    };
}

/// The contract components in force today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractComponents {
    pub contract_id: Uuid,
    pub basic_salary: Money,
    pub housing_allowance: Money,
    pub other_allowances: Money,
    pub weekly_hours: i32,
}

/// One recurring component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayComponent {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Monthly amount (halalas).
    pub amount: Money,
    pub effective_from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
    pub created_at: Timestamp,
}

/// The pay of one employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeePay {
    pub employee_id: Uuid,
    /// Null when no contract is in force today.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub contract: Option<ContractComponents>,
    /// Every recurring component (past, current and future), newest first.
    pub components: Vec<PayComponent>,
    /// Contract components + recurring components valid today (halalas).
    pub monthly_total: Money,
}

/// A new recurring component.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayComponentInput {
    /// Leave it out: the server gives the code the company already uses for this `name_ar` (also in
    /// another spelling), else a new one that no other name has. Sent: `^[A-Z][A-Z0-9_]{0,30}$`, not a
    /// code that the contract or the calculation writes itself (BASIC, ABSENCE, LATE,
    /// LOAN_INSTALLMENT, …) and not a `NAME_…` code: `code` RESERVED_CODE. The code of an allowance with
    /// another name than `name_ar`: 409 `code` CODE_HAS_OTHER_NAME. A code that no allowance of the company's list has:
    /// 400 `code` UNKNOWN_CODE; a new allowance is sent without one.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{0,30}$"))]
    pub code: Option<String>,
    /// 1–100 characters; not the name of a line that the calculation writes (RESERVED_NAME), nor of an allowance the
    /// company switched off (NAME_STOPPED; `code` when that was sent).
    pub name_ar: String,
    /// As `name_ar`. Optional: without it the allowance gets the English name the company already gave
    /// it, else the Arabic name is shown in English too.
    pub name_en: Option<String>,
    /// Monthly amount in halalas, > 0.
    pub amount: Money,
    pub effective_from: CivilDate,
    /// Inclusive; omit for open-ended.
    pub effective_to: Option<CivilDate>,
}

/// Needs `payroll.run.read`. 404 for an unknown employee.
pub async fn employee_pay(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<EmployeePay, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let facts = people::directory::employee_facts(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let today = module.today();
    let contract = people::payroll::employees_for_period(
        &mut tx,
        facts.legal_entity_id,
        today,
        today,
        Some(employee_id),
    )
    .await?
    .into_iter()
    .next()
    .and_then(|employee| employee.contract);
    let components = list_of(&mut tx, employee_id).await?;
    tx.commit().await?;
    let recurring: i64 = components
        .iter()
        .filter(|c| valid_on(c, today))
        .map(|c| c.amount.halalas())
        .sum();
    let fixed = contract.map_or(0, |c| {
        c.basic_salary + c.housing_allowance + c.other_allowances
    });
    Ok(EmployeePay {
        employee_id,
        contract: contract.map(|c| ContractComponents {
            contract_id: c.contract_id,
            basic_salary: Money::from_halalas(c.basic_salary),
            housing_allowance: Money::from_halalas(c.housing_allowance),
            other_allowances: Money::from_halalas(c.other_allowances),
            weekly_hours: c.weekly_hours,
        }),
        components,
        monthly_total: Money::from_halalas(fixed + recurring),
    })
}

pub(crate) fn valid_on(component: &PayComponent, date: NaiveDate) -> bool {
    component.effective_from.as_naive() <= date
        && component
            .effective_to
            .is_none_or(|to| date <= to.as_naive())
}

/// Needs `payroll.component.manage`. 404 for an unknown employee. Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PayComponentInput,
) -> Result<PayComponent, AppError> {
    let name_ar = input.name_ar.trim();
    let sent = |text: &Option<String>| {
        let text = text.as_deref().map(str::trim).unwrap_or_default();
        (!text.is_empty()).then(|| text.to_owned())
    };
    let (code, name_en) = (sent(&input.code), sent(&input.name_en));
    let mut problems = Vec::new();
    if let Some(code) = &code {
        if !is_code(code) {
            problems.push(field_error("code", "INVALID_VALUE"));
        } else if is_reserved_code(code) || is_remembered(code) {
            problems.push(field_error("code", "RESERVED_CODE"));
        }
    }
    for (field, value) in [("name_ar", Some(name_ar)), ("name_en", name_en.as_deref())] {
        let Some(value) = value else { continue };
        if let Some(code) = name_problem(value) {
            problems.push(field_error(field, code));
        }
    }
    if !(1..=MAX_AMOUNT).contains(&input.amount.halalas()) {
        problems.push(field_error("amount", "OUT_OF_RANGE"));
    }
    if input
        .effective_to
        .is_some_and(|to| to.as_naive() < input.effective_from.as_naive())
    {
        problems.push(field_error("effective_to", "BEFORE_EFFECTIVE_FROM"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    if people::directory::employee_facts(&mut tx, employee_id)
        .await?
        .is_none()
    {
        return Err(AppError::not_found());
    }
    let known = known_allowances(&mut tx).await?;
    let mut named = named(name_ar, name_en, &known)?;
    let field = if code.is_some() { "code" } else { "name_ar" };
    if let Some(code) = code {
        // A code is given by the server and never comes back: one of a deleted allowance may still stand in the formulas
        // of a closed run.
        let Some(own) = name_of_code(&code, &known) else {
            return Err(invalid("code", UNKNOWN_CODE));
        };
        if !is_same_allowance(&code, own, &named.name_ar) {
            return Err(conflict(
                "This code belongs to an allowance with another name. Leave the code out, or send its name.",
                "code",
                CODE_HAS_OTHER_NAME,
            ));
        }
        named.stopped = is_stopped(&code, &known);
        named.code = code;
    }
    if named.stopped {
        return Err(invalid(field, NAME_STOPPED));
    }
    let created = insert(
        &mut tx,
        employee_id,
        &named,
        input.amount.halalas(),
        input.effective_from.as_naive(),
        input.effective_to.map(|d| d.as_naive()),
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: COMPONENT_CREATED,
            entity_type: "payroll_pay_component",
            entity_id: Some(created.id),
            before: None,
            after: Some(json!({
                "employee_id": employee_id, "code": created.code, "amount": created.amount,
                "effective_from": created.effective_from, "effective_to": created.effective_to,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Why `value` cannot name an allowance.
pub(crate) fn name_problem(value: &str) -> Option<&'static str> {
    if !(1..=100).contains(&value.chars().count()) {
        Some("INVALID_VALUE")
    } else if is_reserved_name(value) {
        Some("RESERVED_NAME")
    } else {
        None
    }
}

/// The code and the names of an allowance called `name_ar`: the code the company already uses for it, else a new one;
/// the English name as given, else the one the company gave it, else the Arabic name.
pub(crate) fn named(
    name_ar: &str,
    name_en: Option<String>,
    known: &[Known],
) -> Result<Named, AppError> {
    let code = code_for(name_ar, known)?;
    Ok(Named {
        stopped: is_stopped(&code, known),
        code,
        name_ar: name_ar.to_owned(),
        name_en: name_en
            .or_else(|| same_name(name_ar, known).map(|known| known.name_en.clone()))
            .unwrap_or_else(|| name_ar.to_owned()),
    })
}

/// What a component is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// The company gives it to nobody new (T-0280 S2).
    pub stopped: bool,
}

/// The name a code has already, in the company's list or as a ready allowance.
fn name_of_code<'a>(code: &str, known: &'a [Known]) -> Option<&'a str> {
    let own = known.iter().find(|k| k.code == code);
    own.map(|k| k.name_ar.as_str()).or_else(|| {
        ready_allowance(code)
            .filter(|ready| !known.iter().any(|k| ready.is_own_item(&k.code, &k.name_ar)))
            .map(|ready| ready.name_ar)
    })
}

fn is_stopped(code: &str, known: &[Known]) -> bool {
    match known.iter().find(|k| k.code == code) {
        Some(known) => known.stopped,
        None => ready_allowance(code).is_some_and(|ready| ready.starts_off),
    }
}

/// Writes one component (the caller checked it and audits). The company's list shows its name (T-0280 S2); the row keeps
/// the name the employee's, else the company's, earlier rows of the code have: payslips calculated before the list are
/// printed with it.
pub(crate) async fn insert(
    tx: &mut TenantTx,
    employee_id: Uuid,
    named: &Named,
    amount: i64,
    from: NaiveDate,
    to: Option<NaiveDate>,
) -> Result<PayComponent, AppError> {
    if let Some(ready) = ready_allowance(&named.code) {
        // Its names stay those of the ready list, in whatever spelling the first one was sent (q1007-2); else the trigger of
        // 0129 takes the sent name, except for TRANSPORT.
        sqlx::query(
            "INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant_id, code) DO NOTHING",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(ready.code)
        .bind(ready.name_ar)
        .bind(ready.name_en)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write a ready allowance"))?;
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, \
         effective_from, effective_to) \
         SELECT $1, $2, $3, COALESCE(o.name_ar, $4), COALESCE(o.name_en, $5), $6, $7, $8 \
         FROM (SELECT 1) one LEFT JOIN LATERAL ( \
             SELECT c.name_ar, c.name_en FROM payroll_pay_components c WHERE c.tenant_id = $1 AND c.code = $3 \
             ORDER BY (c.employee_id = $2) DESC, c.effective_from DESC, c.created_at DESC, c.id DESC LIMIT 1) o ON true \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(&named.code)
    .bind(&named.name_ar)
    .bind(&named.name_en)
    .bind(amount)
    .bind(from)
    .bind(to)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert pay component"))?;
    if named.name_en != named.name_ar {
        // As for the name of an entry: only a missing English name is filled in.
        sqlx::query(
            "UPDATE payroll_allowances SET name_en = $3 WHERE tenant_id = $1 AND code = $2 AND name_en IS NULL",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&named.code)
        .bind(&named.name_en)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("fill in the English name of an allowance"))?;
    }
    let row = sqlx::query(concat!(components_from!(), " AND c.id = $2"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read pay component"))?;
    to_component(&row).map_err(query_failed("decode pay component"))
}

/// Ends `component` on the day before `from`; one that starts on `from` never paid and goes (T-0278).
pub(crate) async fn end_before(
    tx: &mut TenantTx,
    component: &PayComponent,
    from: NaiveDate,
) -> Result<(), AppError> {
    let last = from.pred_opt().ok_or_else(AppError::internal)?;
    let query = if last < component.effective_from.as_naive() {
        sqlx::query(
            "DELETE FROM payroll_pay_components WHERE tenant_id = $1 AND id = $2 AND effective_from > $3",
        )
    } else {
        sqlx::query(
            "UPDATE payroll_pay_components SET effective_to = $3 WHERE tenant_id = $1 AND id = $2",
        )
    };
    let done = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(component.id)
        .bind(last)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("end pay component"))?
        .rows_affected();
    if done == 1 {
        Ok(())
    } else {
        Err(AppError::internal())
    }
}

/// Needs `payroll.component.manage`. 404 for an unknown component. Audited. (Past payslips keep
/// their own lines: deleting a component never changes a calculated run.)
pub async fn delete(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    component_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    let row = sqlx::query(
        "DELETE FROM payroll_pay_components WHERE tenant_id = $1 AND id = $2 \
         RETURNING id, employee_id, code, name_ar, name_en, amount, effective_from, effective_to, created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(component_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("delete pay component"))?
    .ok_or_else(AppError::not_found)?;
    let deleted = to_component(&row).map_err(query_failed("decode pay component"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: COMPONENT_DELETED,
            entity_type: "payroll_pay_component",
            entity_id: Some(deleted.id),
            before: Some(json!({
                "employee_id": deleted.employee_id, "code": deleted.code, "amount": deleted.amount,
            })),
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A code and the names it has in the company.
#[derive(sqlx::FromRow)]
pub(crate) struct Known {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub stopped: bool,
}

/// Held until the transaction ends: two people who add or change allowances at the same moment do it one after the other,
/// so each sees the other's code. Taken before the lock of any run.
pub(crate) async fn hold_allowance_codes(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('pay_components:' || $1::text, 0))")
        .bind(tenant)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock pay component codes"))?;
    Ok(())
}

/// The allowances of the company's list, oldest first ([`hold_allowance_codes`] first). Only the names of today: the older
/// name of a renamed item, still on employees' rows, belongs to nobody and makes a new item.
pub(crate) async fn known_allowances(tx: &mut TenantTx) -> Result<Vec<Known>, AppError> {
    hold_allowance_codes(tx).await?;
    sqlx::query_as(
        "SELECT code, name_ar, COALESCE(name_en, name_ar) AS name_en, stopped_at IS NOT NULL AS stopped \
         FROM payroll_allowances WHERE tenant_id = $1 ORDER BY created_at, code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read pay component codes"))
}

/// [`match_key`] without the Arabic article: «بدل سكن» and «بدل السكن» are one allowance (T-0230). Only
/// for allowances; the names of entries keep their own key, which the database holds.
pub(crate) fn allowance_key(name: &str) -> String {
    let words: Vec<String> = match_key(name)
        .split(' ')
        .map(|word| match word.strip_prefix("ال") {
            Some(rest) if rest.chars().count() >= 3 => rest.to_owned(),
            _ => word.to_owned(),
        })
        .collect();
    words.join(" ")
}

/// The allowance the company already calls `name_ar`, in any spelling. Where older data has the name
/// with and without the article under two codes, the one written the same way wins.
fn same_name<'a>(name_ar: &str, known: &'a [Known]) -> Option<&'a Known> {
    let (spelled, key) = (match_key(name_ar), allowance_key(name_ar));
    known
        .iter()
        .find(|k| match_key(&k.name_ar) == spelled)
        .or_else(|| known.iter().find(|k| allowance_key(&k.name_ar) == key))
        .or_else(|| {
            known
                .iter()
                .find(|k| is_same_allowance(&k.code, &k.name_ar, name_ar))
        })
}

/// The allowance with this code, called `own`, is what somebody means by `name_ar`. A ready one that still has a name of ours
/// also answers to the older ones; one the company named itself does not.
pub(crate) fn is_same_allowance(code: &str, own: &str, name_ar: &str) -> bool {
    allowance_key(own) == allowance_key(name_ar)
        || ready_allowance(code)
            .is_some_and(|ready| ready.is_called(own) && ready.is_called(name_ar))
}

/// The code of an allowance that came without one. Columns, payslips and reports join allowances by code, so a name the
/// company has gets the code it has; any other gets a [`fresh_code`].
fn code_for(name_ar: &str, known: &[Known]) -> Result<String, AppError> {
    match same_name(name_ar, known) {
        Some(same) => Ok(same.code.clone()),
        None => fresh_code(name_ar, known),
    }
}

/// The code of a name the company does not have: the one reserved for a ready allowance of that name, else a random one
/// (64 bits), as `payroll_entry_names` has. Never made from the name: the code of a deleted item does not come back with its
/// name, and a closed run that still names it reads no other item.
pub(crate) fn fresh_code(name_ar: &str, known: &[Known]) -> Result<String, AppError> {
    let is_free = |ready: &ReadyAllowance| {
        known
            .iter()
            .all(|k| k.code != ready.code && !ready.is_own_item(&k.code, &k.name_ar))
    };
    let ready = READY_ALLOWANCES
        .iter()
        .find(|ready| ready.is_called(name_ar) && is_free(ready));
    if let Some(ready) = ready {
        return Ok(ready.code.to_owned());
    }
    let mut random = [0u8; 8];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| AppError::internal())?;
    Ok(format!("PAY_{:016X}", u64::from_be_bytes(random)))
}

pub(crate) async fn list_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<PayComponent>, AppError> {
    let rows = sqlx::query(concat!(
        components_from!(),
        " AND c.employee_id = $2 ORDER BY c.effective_from DESC, c.code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list pay components"))?;
    rows.iter()
        .map(to_component)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode pay component"))
}

/// (code, monthly amount) of the recurring components of each employee valid on the given day
/// (`(employee, day)` pairs), by code.
pub(crate) async fn recurring_on(
    tx: &mut TenantTx,
    days: &[(Uuid, NaiveDate)],
) -> Result<HashMap<Uuid, Vec<(String, i64)>>, AppError> {
    let ids: Vec<Uuid> = days.iter().map(|(id, _)| *id).collect();
    let dates: Vec<NaiveDate> = days.iter().map(|(_, day)| *day).collect();
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT c.employee_id, c.code, c.amount FROM payroll_pay_components c \
         JOIN UNNEST($2::uuid[], $3::date[]) AS d (employee_id, day) ON d.employee_id = c.employee_id \
         WHERE c.tenant_id = $1 AND c.effective_from <= d.day AND (c.effective_to IS NULL OR c.effective_to >= d.day) \
         ORDER BY c.employee_id, c.code, c.effective_from",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(&dates)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read recurring components"))?;
    let mut out: HashMap<Uuid, Vec<(String, i64)>> = HashMap::new();
    for (employee, code, amount) in rows {
        out.entry(employee).or_default().push((code, amount));
    }
    Ok(out)
}

/// The names the company gives its allowances now: what the calculation writes on the payslips it makes (T-0280 S2).
pub(crate) async fn current_names(
    tx: &mut TenantTx,
) -> Result<HashMap<String, PayComponentName>, AppError> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT code, name_ar, COALESCE(name_en, name_ar) FROM payroll_allowances WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the names of the allowances"))?;
    Ok(rows
        .into_iter()
        .map(|(code, name_ar, name_en)| {
            let name = PayComponentName {
                code: code.clone(),
                name_ar,
                name_en,
            };
            (code, name)
        })
        .collect())
}

/// (person, last paid day) of a month that ends on `to`: the day whose recurring allowances count. As the contract's own pay
/// (`people::payroll::employees_for_period`): never one that starts after his contract (q970-10).
pub(crate) fn last_paid_days(
    employees: &[people::payroll::PayrollEmployee],
    to: NaiveDate,
) -> Vec<(Uuid, NaiveDate)> {
    employees
        .iter()
        .map(|e| {
            let ends = [e.end_date, e.contract_end].into_iter().flatten();
            (e.id, ends.fold(to, NaiveDate::min))
        })
        .collect()
}

fn to_component(row: &sqlx::postgres::PgRow) -> Result<PayComponent, sqlx::Error> {
    let from: NaiveDate = row.try_get("effective_from")?;
    let to: Option<NaiveDate> = row.try_get("effective_to")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    Ok(PayComponent {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        amount: Money::from_halalas(row.try_get("amount")?),
        effective_from: CivilDate::from_naive(from),
        effective_to: to.map(CivilDate::from_naive),
        created_at: Timestamp::from_datetime(created),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(code: &str, name_ar: &str) -> Known {
        Known {
            code: code.to_owned(),
            name_ar: name_ar.to_owned(),
            name_en: "Synthetic".to_owned(),
            stopped: false,
        }
    }

    fn code(name_ar: &str, known: &[Known]) -> String {
        code_for(name_ar, known).unwrap()
    }

    #[test]
    fn a_name_has_one_code_and_a_code_never_comes_from_a_name() {
        let phone = code("بدل الجوال", &[]);
        assert!(is_code(&phone) && !is_reserved_code(&phone) && !is_remembered(&phone));
        assert!(phone.starts_with("PAY_") && phone.len() == 20);
        // Nothing is left of it: the same name gets another code.
        assert_ne!(code("بدل الجوال", &[]), phone);
        // What the company uses for the name wins, in any spelling, also a code typed by hand in an older release.
        let company = [known(&phone, "بدل الجوال"), known("FOOD", "بدل طعام")];
        for name in ["بدل الجوال", " بَدل  الجوال ", "بدل جوال"] {
            assert_eq!(code(name, &company), phone);
        }
        assert_eq!(code("بدل طعام", &company), "FOOD");
        // T-0230: the article makes no other allowance; a name written the same way wins.
        assert_eq!(code("بدل سكن", &[known("HOME", "بدل السكن")]), "HOME");
        let both = [known("HOME", "بدل السكن"), known("HOME2", "بدل سكن")];
        assert_eq!(code("بدل سكن", &both), "HOME2");
        // The codes of the ready allowances stay theirs; one the company renamed is not given to another.
        for name in ["بدل النقل", "بدل نقل"] {
            assert_eq!(code(name, &[]), "TRANSPORT");
        }
    }

    /// S3b: a company that has the allowance under a code of its own keeps that one and is not given the ready one.
    #[test]
    fn a_ready_allowance_is_only_for_who_has_none_like_it() {
        for name in ["بدل الهاتف", "بدل هاتف"] {
            assert_eq!(code(name, &[]), "PAY_READY_MOBILE");
        }
        assert_eq!(code("بدل الهاتف", &[known("PAY_1", "بدل هاتف")]), "PAY_1");
        // Under another name: a new item of its own, as before.
        for own in ["PHONE", "MOBILE_ALLOWANCE"] {
            let given = code("بدل الهاتف", &[known(own, "بدل اتصال")]);
            assert!(given.starts_with("PAY_") && !given.starts_with("PAY_READY"));
        }
        // The older name of a ready one: no second allowance, unless the company named its own so, or the ready one otherwise.
        for name in ["بدل مواصلات", "بدل النقل", "بدل نقل"] {
            assert_eq!(code(name, &[]), "TRANSPORT");
            assert_eq!(code(name, &[known("TRANSPORT", "بدل مواصلات")]), "TRANSPORT");
            assert_eq!(code(name, &[known("TRANSPORT", "بدل النقل")]), "TRANSPORT");
            assert!(code(name, &[known("TRANSPORT", "بدل سيارة")]).starts_with("PAY_"));
        }
        let both = [
            known("TRANSPORT", "بدل مواصلات"),
            known("PAY_1", "بدل النقل"),
        ];
        assert_eq!(code("بدل نقل", &both), "PAY_1");
        assert!(is_stopped("COMMISSION_ALLOWANCE", &[]) && !is_stopped("TRANSPORT", &[]));
        assert!(!is_stopped(
            "COMMISSION_ALLOWANCE",
            &[known("COMMISSION_ALLOWANCE", "عمولة")]
        ));
        for ready in &READY_ALLOWANCES {
            assert!(is_code(ready.code) && !is_reserved_code(ready.code));
            assert!(name_problem(ready.name_ar).is_none() && name_problem(ready.name_en).is_none());
        }
    }
}
