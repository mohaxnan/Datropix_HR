//! Payroll calculation settings (card T-0251 S1, migration 0114): choices that were fixed in the code, as a company
//! default with an optional value per pay group.
//!
//! - Four settings today, the day rules of a run ([`crate::calc::DayRules`]): the day basis (what the monthly wage is
//!   divided by for the wage of a day), the proration (how a month worked in part is paid), and how the payslip shows the
//!   days before joining ([`JoinerDifference`], T-0278 S7) and the days of annual leave ([`PaidLeaveDifference`], T-0280
//!   S7): lines only, never what is paid. The built-in values
//!   are the behaviour before the settings existed, so a company that never opens them sees no change.
//! - A scope states a value or not: a pay group that states nothing follows the company default, and the company
//!   the built-in value. The answer marks what is inherited.
//! - A run takes the values of its pay group when it is opened and keeps them (database triggers of 0114,
//!   `PayrollRun::day_rules`): a change reaches the runs opened after it, never an open or a closed month. So a
//!   change is no input of an open run (`crate::inputs`).
//! - Offered values ([`OFFERED_DAY_BASES`], [`OFFERED_PRORATIONS`]): the card lets the settings offer only what the
//!   law check of the day basis clears (`ai-workspace/research/`, not written yet), and the parts of payroll that
//!   price a day outside the month's calculation still use 30 days (corrections of an earlier payslip, the sick
//!   leave review, attendance differences of an earlier month, the day divisor shown on the payslip). Until both
//!   are done only the built-in values are offered; every other value is refused (400 [`NOT_OFFERED`]). The
//!   calculation itself already follows whatever a run carries ([`crate::calc`]).
//!
//! - The proration DAYS_BEFORE_JOINING (T-0278 S7) is known and calculated but not offered: ADR-0018 offers no rule that
//!   can pay less than the days of the calendar before the lawyer answers. [`ProrationChoice`] says for every value in
//!   which months it pays less, worked out by the calculation itself.
//!
//! Rights: `payroll.run.read` to read, `payroll.component.manage` to change (the right of the other payroll
//! settings, `tenancy::settings`). Every change is audited with the old and the new value.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::calc::{
    DayBasis, DayRules, JoinerDifference, PaidLeaveDifference, Proration, SalaryChangeInMonth,
    paid_share,
};
use crate::group_rights::{GroupRight, on_group};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, invalid, query_failed};

pub const CALCULATION_SETTINGS_UPDATED: Action = Action::new("payroll.calculation_setting.update");

/// 400 detail code (fields `day_basis`, `proration`, `joiner_difference`, `paid_leave_difference`): a value the settings do not offer (yet).
pub const NOT_OFFERED: &str = "NOT_OFFERED";

/// The day bases a company may choose today (see the module text).
pub const OFFERED_DAY_BASES: &[DayBasis] = &[DayBasis::Days30];
/// The prorations a company may choose today (see the module text).
pub const OFFERED_PRORATIONS: &[Proration] = &[Proration::CalendarDays];

/// The ways to show the days before joining a company may choose today.
pub const OFFERED_SALARY_CHANGES_IN_MONTH: &[SalaryChangeInMonth] = &[
    SalaryChangeInMonth::WholeMonth,
    SalaryChangeInMonth::FromItsDay,
];
pub const OFFERED_JOINER_DIFFERENCES: &[JoinerDifference] =
    &[JoinerDifference::InPay, JoinerDifference::OwnLines];
/// The ways to show the days of annual leave a company may choose today.
pub const OFFERED_PAID_LEAVE_DIFFERENCES: &[PaidLeaveDifference] =
    &[PaidLeaveDifference::InPay, PaidLeaveDifference::OwnLines];
const PRORATIONS: [Proration; 3] = [
    Proration::CalendarDays,
    Proration::DayBasis,
    Proration::DaysBeforeJoining,
];

/// What a proration means for the pay, so that a screen can say it beside the choice (T-0278 S7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ProrationChoice {
    pub proration: Proration,
    /// It can be chosen today (`offered_prorations`).
    pub offered: bool,
    /// The lengths of month (28 to 31 days) in which somebody who JOINS inside the month can be paid less than by the days
    /// of the calendar; empty = never. With the `day_basis` of this answer.
    pub joiner_paid_less_in: Vec<i64>,
    /// The same for somebody who LEAVES inside the month.
    pub leaver_paid_less_in: Vec<i64>,
    /// What somebody who joins on the 16th of a month of 31 days is paid.
    pub example: ProrationExample,
}

/// `paid_days` / `of_days` of every fixed component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ProrationExample {
    pub days_in_month: i64,
    /// The day of the month he joined.
    pub joined_on: i64,
    pub paid_days: i64,
    pub of_days: i64,
}

impl ProrationChoice {
    fn of(proration: Proration, day_basis: DayBasis) -> Self {
        const MONTH: i64 = 31;
        const JOINED: i64 = 16;
        let rules = DayRules {
            day_basis,
            proration,
            ..DayRules::default()
        };
        // Days worked out of the month, against the same days of the calendar.
        let less = |days_in_month: i64, before: i64, employed: i64| {
            let (paid, of) = paid_share(rules, days_in_month, before, employed);
            paid * days_in_month < employed * of
        };
        let months_in_which = |found: &dyn Fn(i64, i64) -> bool| -> Vec<i64> {
            (28..=31)
                .filter(|month| (1..*month).any(|days| found(*month, days)))
                .collect()
        };
        let (paid_days, of_days) = paid_share(rules, MONTH, JOINED - 1, MONTH - JOINED + 1);
        ProrationChoice {
            proration,
            offered: OFFERED_PRORATIONS.contains(&proration),
            joiner_paid_less_in: months_in_which(&|month, before| {
                less(month, before, month - before)
            }),
            leaver_paid_less_in: months_in_which(&|month, employed| less(month, 0, employed)),
            example: ProrationExample {
                days_in_month: MONTH,
                joined_on: JOINED,
                paid_days,
                of_days,
            },
        }
    }
}

/// The calculation settings of the company or of one pay group, as the next run opened will take them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CalculationSettings {
    /// The pay group these are the settings of; null = the company default.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group_id: Option<Uuid>,
    /// What the monthly wage is divided by for the wage of a day, in the runs opened from now on.
    pub day_basis: DayBasis,
    /// `day_basis` is not stated here: a pay group follows the company default, the company the built-in value.
    pub day_basis_inherited: bool,
    /// How a month worked in part is paid, in the runs opened from now on.
    pub proration: Proration,
    /// `proration` is not stated here: a pay group follows the company default, the company the built-in value.
    pub proration_inherited: bool,
    /// The day bases that can be chosen; every other value is refused (400 `day_basis` NOT_OFFERED).
    pub offered_day_bases: Vec<DayBasis>,
    /// The prorations that can be chosen; every other value is refused (400 `proration` NOT_OFFERED).
    pub offered_prorations: Vec<Proration>,
    /// Every proration there is, also one that is not offered, with what it means for the pay (T-0278 S7). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub proration_choices: Vec<ProrationChoice>,
    /// How the payslips of the runs opened from now on show the days before joining (T-0278 S7). It changes no net. Always
    /// sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub joiner_difference: JoinerDifference,
    /// `joiner_difference` is not stated here, as `proration_inherited`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub joiner_difference_inherited: bool,
    /// The values of `joiner_difference` that can be chosen. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub offered_joiner_differences: Vec<JoinerDifference>,
    /// How the payslips of the runs opened from now on show the days of annual leave (T-0280 S7). It changes no net. Always
    /// sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub paid_leave_difference: PaidLeaveDifference,
    /// `paid_leave_difference` is not stated here, as `proration_inherited`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub paid_leave_difference_inherited: bool,
    /// The values of `paid_leave_difference` that can be chosen. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub offered_paid_leave_differences: Vec<PaidLeaveDifference>,
    /// What the runs opened from now on pay for the days before a salary change inside the month (T-0280 S7). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub salary_change_in_month: SalaryChangeInMonth,
    /// `salary_change_in_month` is not stated here, as `proration_inherited`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub salary_change_in_month_inherited: bool,
    /// The values of `salary_change_in_month` that can be chosen. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub offered_salary_changes_in_month: Vec<SalaryChangeInMonth>,
}

/// What the company or a pay group states from now on. It replaces what was stated: a value that is null or left
/// out is not stated (inherited).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CalculationSettingsInput {
    /// One of `offered_day_bases`, or null.
    pub day_basis: Option<DayBasis>,
    /// One of `offered_prorations`, or null.
    pub proration: Option<Proration>,
    /// One of `offered_joiner_differences`, or null (T-0278 S7).
    pub joiner_difference: Option<JoinerDifference>,
    /// One of `offered_paid_leave_differences`, or null (T-0280 S7).
    pub paid_leave_difference: Option<PaidLeaveDifference>,
    /// One of `offered_salary_changes_in_month`, or null (T-0280 S7).
    pub salary_change_in_month: Option<SalaryChangeInMonth>,
}

/// What one scope states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Stated {
    day_basis: Option<DayBasis>,
    proration: Option<Proration>,
    joiner_difference: Option<JoinerDifference>,
    paid_leave_difference: Option<PaidLeaveDifference>,
    salary_change_in_month: Option<SalaryChangeInMonth>,
}

impl Stated {
    fn of(input: &CalculationSettingsInput) -> Self {
        Stated {
            day_basis: input.day_basis,
            proration: input.proration,
            joiner_difference: input.joiner_difference,
            paid_leave_difference: input.paid_leave_difference,
            salary_change_in_month: input.salary_change_in_month,
        }
    }

    /// For the audit row, which is about the settings row of the scope (`entity_id`) and keeps the changed values.
    fn as_json(self) -> serde_json::Value {
        json!({
            "day_basis": self.day_basis,
            "proration": self.proration,
            "joiner_difference": self.joiner_difference,
            "paid_leave_difference": self.paid_leave_difference,
            "salary_change_in_month": self.salary_change_in_month,
        })
    }
}

fn to_stated(row: &sqlx::postgres::PgRow) -> Result<Stated, sqlx::Error> {
    let day_basis: Option<String> = row.try_get("day_basis")?;
    let proration: Option<String> = row.try_get("proration")?;
    let joiner_difference: Option<String> = row.try_get("joiner_difference")?;
    let paid_leave_difference: Option<String> = row.try_get("paid_leave_difference")?;
    let salary_change_in_month: Option<String> = row.try_get("salary_change_in_month")?;
    Ok(Stated {
        day_basis: day_basis
            .map(|value| {
                DayBasis::from_db(&value)
                    .ok_or_else(|| sqlx::Error::Decode("unknown day basis".into()))
            })
            .transpose()?,
        proration: proration
            .map(|value| {
                Proration::from_db(&value)
                    .ok_or_else(|| sqlx::Error::Decode("unknown proration".into()))
            })
            .transpose()?,
        joiner_difference: joiner_difference
            .map(|value| {
                JoinerDifference::from_db(&value)
                    .ok_or_else(|| sqlx::Error::Decode("unknown joiner difference".into()))
            })
            .transpose()?,
        paid_leave_difference: paid_leave_difference
            .map(|value| {
                PaidLeaveDifference::from_db(&value)
                    .ok_or_else(|| sqlx::Error::Decode("unknown paid leave difference".into()))
            })
            .transpose()?,
        salary_change_in_month: salary_change_in_month
            .map(|value| {
                SalaryChangeInMonth::from_db(&value)
                    .ok_or_else(|| sqlx::Error::Decode("unknown salary change in a month".into()))
            })
            .transpose()?,
    })
}

macro_rules! stated_of_scope {
    () => {
        "SELECT day_basis, proration, joiner_difference, paid_leave_difference, salary_change_in_month \
         FROM payroll_calculation_settings \
         WHERE tenant_id = $1 AND pay_group_id IS NOT DISTINCT FROM $2"
    };
}

const STATED_OF_SCOPE: &str = stated_of_scope!();
const STATED_OF_SCOPE_FOR_CHANGE: &str = concat!(stated_of_scope!(), " FOR UPDATE");

fn decode(row: Option<sqlx::postgres::PgRow>) -> Result<Stated, AppError> {
    row.as_ref()
        .map(to_stated)
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(query_failed("decode calculation settings"))
}

/// What the scope states (`None` = the company); nothing when it has no row.
async fn stated(tx: &mut TenantTx, pay_group_id: Option<Uuid>) -> Result<Stated, AppError> {
    let row = sqlx::query(STATED_OF_SCOPE)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read calculation settings"))?;
    decode(row)
}

/// [`stated`] with the row locked until the transaction ends, so two changes of one scope follow each other.
async fn stated_for_change(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
) -> Result<Stated, AppError> {
    let row = sqlx::query(STATED_OF_SCOPE_FOR_CHANGE)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("lock calculation settings"))?;
    decode(row)
}

/// 404 for a pay group the company does not have.
async fn known_group(tx: &mut TenantTx, pay_group_id: Uuid) -> Result<(), AppError> {
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the pay group of calculation settings"))?;
    if known {
        Ok(())
    } else {
        Err(AppError::not_found())
    }
}

/// The answer for a scope that states `own`, above a company default that states `company` (the same for the
/// company itself).
fn answer(pay_group_id: Option<Uuid>, own: Stated, company: Stated) -> CalculationSettings {
    let built_in = DayRules::default();
    let day_basis = own
        .day_basis
        .or(company.day_basis)
        .unwrap_or(built_in.day_basis);
    CalculationSettings {
        pay_group_id,
        day_basis,
        day_basis_inherited: own.day_basis.is_none(),
        proration: own
            .proration
            .or(company.proration)
            .unwrap_or(built_in.proration),
        proration_inherited: own.proration.is_none(),
        offered_day_bases: OFFERED_DAY_BASES.to_vec(),
        offered_prorations: OFFERED_PRORATIONS.to_vec(),
        proration_choices: PRORATIONS
            .map(|proration| ProrationChoice::of(proration, day_basis))
            .to_vec(),
        joiner_difference: own
            .joiner_difference
            .or(company.joiner_difference)
            .unwrap_or(built_in.joiner_difference),
        joiner_difference_inherited: own.joiner_difference.is_none(),
        offered_joiner_differences: OFFERED_JOINER_DIFFERENCES.to_vec(),
        paid_leave_difference: own
            .paid_leave_difference
            .or(company.paid_leave_difference)
            .unwrap_or(built_in.paid_leave_difference),
        paid_leave_difference_inherited: own.paid_leave_difference.is_none(),
        offered_paid_leave_differences: OFFERED_PAID_LEAVE_DIFFERENCES.to_vec(),
        salary_change_in_month: own
            .salary_change_in_month
            .or(company.salary_change_in_month)
            .unwrap_or(built_in.salary_change_in_month),
        salary_change_in_month_inherited: own.salary_change_in_month.is_none(),
        offered_salary_changes_in_month: OFFERED_SALARY_CHANGES_IN_MONTH.to_vec(),
    }
}

async fn read(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
) -> Result<CalculationSettings, AppError> {
    let company = stated(tx, None).await?;
    let own = match pay_group_id {
        Some(group) => stated(tx, Some(group)).await?,
        None => company,
    };
    Ok(answer(pay_group_id, own, company))
}

/// The day rules a run of this pay group opened now would take.
pub(crate) async fn day_rules(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
) -> Result<DayRules, AppError> {
    let settings = read(tx, pay_group_id).await?;
    Ok(DayRules {
        day_basis: settings.day_basis,
        proration: settings.proration,
        joiner_difference: settings.joiner_difference,
        paid_leave_difference: settings.paid_leave_difference,
        salary_change_in_month: settings.salary_change_in_month,
    })
}

/// 400 [`NOT_OFFERED`] for a value outside the offered ones.
fn offered(input: &CalculationSettingsInput) -> Result<(), AppError> {
    if input
        .day_basis
        .is_some_and(|value| !OFFERED_DAY_BASES.contains(&value))
    {
        return Err(invalid("day_basis", NOT_OFFERED));
    }
    if input
        .proration
        .is_some_and(|value| !OFFERED_PRORATIONS.contains(&value))
    {
        return Err(invalid("proration", NOT_OFFERED));
    }
    if input
        .joiner_difference
        .is_some_and(|value| !OFFERED_JOINER_DIFFERENCES.contains(&value))
    {
        return Err(invalid("joiner_difference", NOT_OFFERED));
    }
    if input
        .paid_leave_difference
        .is_some_and(|value| !OFFERED_PAID_LEAVE_DIFFERENCES.contains(&value))
    {
        return Err(invalid("paid_leave_difference", NOT_OFFERED));
    }
    if input
        .salary_change_in_month
        .is_some_and(|value| !OFFERED_SALARY_CHANGES_IN_MONTH.contains(&value))
    {
        return Err(invalid("salary_change_in_month", NOT_OFFERED));
    }
    Ok(())
}

/// Needs `payroll.run.read`. The settings of the company (`pay_group_id` None) or of one pay group, with what is
/// inherited and what can be chosen. 404 unknown pay group.
pub async fn get(
    module: &Payroll,
    caller: &Caller<'_>,
    pay_group_id: Option<Uuid>,
) -> Result<CalculationSettings, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match pay_group_id {
        Some(group) => on_group(&mut tx, caller, GroupRight::View, group).await?,
        None => caller.require(&mut tx, RUN_READ).await?,
    }
    if let Some(group) = pay_group_id {
        known_group(&mut tx, group).await?;
    }
    let settings = read(&mut tx, pay_group_id).await?;
    tx.commit().await?;
    Ok(settings)
}

/// Needs `payroll.component.manage`. What the company (`pay_group_id` None) or one pay group states from now on;
/// it replaces what was stated. The runs opened after it take it; no existing run changes. 404 unknown pay group;
/// 400 `day_basis` / `proration` [`NOT_OFFERED`]. Audited with the old and the new value when something changed.
pub async fn set(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Option<Uuid>,
    input: &CalculationSettingsInput,
) -> Result<CalculationSettings, AppError> {
    offered(input)?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match pay_group_id {
        Some(group) => on_group(&mut tx, caller, GroupRight::ChangeSettings, group).await?,
        None => caller.require(&mut tx, COMPONENT_MANAGE).await?,
    }
    if let Some(group) = pay_group_id {
        known_group(&mut tx, group).await?;
    }
    let before = stated_for_change(&mut tx, pay_group_id).await?;
    let after = Stated::of(input);
    if after != before {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, day_basis, proration, joiner_difference, \
               paid_leave_difference, salary_change_in_month) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT ON CONSTRAINT payroll_calculation_settings_scope \
             DO UPDATE SET day_basis = EXCLUDED.day_basis, proration = EXCLUDED.proration, \
               joiner_difference = EXCLUDED.joiner_difference, \
               paid_leave_difference = EXCLUDED.paid_leave_difference, \
               salary_change_in_month = EXCLUDED.salary_change_in_month \
             RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .bind(after.day_basis.map(DayBasis::as_db))
        .bind(after.proration.map(Proration::as_db))
        .bind(after.joiner_difference.map(JoinerDifference::as_db))
        .bind(after.paid_leave_difference.map(PaidLeaveDifference::as_db))
        .bind(after.salary_change_in_month.map(SalaryChangeInMonth::as_db))
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("write calculation settings"))?;
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: CALCULATION_SETTINGS_UPDATED,
                entity_type: "payroll_calculation_settings",
                entity_id: Some(id),
                before: Some(before.as_json()),
                after: Some(after.as_json()),
            },
        )
        .await?;
    }
    let settings = read(&mut tx, pay_group_id).await?;
    tx.commit().await?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALENDAR: Stated = Stated {
        day_basis: Some(DayBasis::CalendarDays),
        proration: Some(Proration::DayBasis),
        joiner_difference: None,
        paid_leave_difference: None,
        salary_change_in_month: None,
    };

    #[test]
    fn a_scope_that_states_nothing_follows_the_one_above() {
        // Nobody states anything: the built-in values, the behaviour before the settings.
        let company = answer(None, Stated::default(), Stated::default());
        assert_eq!(
            (company.day_basis, company.proration),
            (DayBasis::Days30, Proration::CalendarDays)
        );
        assert!(company.day_basis_inherited && company.proration_inherited);
        assert_eq!(company.pay_group_id, None);

        // The company states both: its own answer is not inherited, a silent group's is.
        let company = answer(None, CALENDAR, CALENDAR);
        assert_eq!(company.day_basis, DayBasis::CalendarDays);
        assert!(!company.day_basis_inherited && !company.proration_inherited);
        let group = Uuid::from_u128(7);
        let silent = answer(Some(group), Stated::default(), CALENDAR);
        assert_eq!(
            (silent.day_basis, silent.proration),
            (DayBasis::CalendarDays, Proration::DayBasis)
        );
        assert!(silent.day_basis_inherited && silent.proration_inherited);
        assert_eq!(silent.pay_group_id, Some(group));

        // A group that states one value keeps the company's other one.
        let own = Stated {
            day_basis: Some(DayBasis::Days30),
            ..Stated::default()
        };
        let stating = answer(Some(group), own, CALENDAR);
        assert_eq!(
            (stating.day_basis, stating.proration),
            (DayBasis::Days30, Proration::DayBasis)
        );
        assert!(!stating.day_basis_inherited && stating.proration_inherited);
    }

    #[test]
    fn only_offered_values_pass() {
        let built_in = DayRules::default();
        assert!(OFFERED_DAY_BASES.contains(&built_in.day_basis));
        assert!(OFFERED_PRORATIONS.contains(&built_in.proration));
        assert!(offered(&CalculationSettingsInput::default()).is_ok());
        for value in OFFERED_DAY_BASES {
            let input = CalculationSettingsInput {
                day_basis: Some(*value),
                ..CalculationSettingsInput::default()
            };
            assert!(offered(&input).is_ok());
        }
        let code = |input: CalculationSettingsInput| {
            offered(&input).err().map(|error| {
                error
                    .details
                    .iter()
                    .map(|d| format!("{}:{}", d.field, d.code))
                    .collect::<Vec<_>>()
            })
        };
        for value in [DayBasis::Days30, DayBasis::CalendarDays] {
            let refused = code(CalculationSettingsInput {
                day_basis: Some(value),
                ..CalculationSettingsInput::default()
            });
            let expected = (!OFFERED_DAY_BASES.contains(&value))
                .then(|| vec!["day_basis:NOT_OFFERED".to_owned()]);
            assert_eq!(refused, expected);
        }
        for value in PRORATIONS {
            let refused = code(CalculationSettingsInput {
                proration: Some(value),
                ..CalculationSettingsInput::default()
            });
            let expected = (!OFFERED_PRORATIONS.contains(&value))
                .then(|| vec!["proration:NOT_OFFERED".to_owned()]);
            assert_eq!(refused, expected);
        }
    }

    /// T-0278 S7: the screen says beside each value where it pays less than the days of the calendar. Since T-0286 none does: the
    /// calculation raises it.
    #[test]
    fn no_proration_pays_less_than_the_days_of_the_calendar() {
        let choices = answer(None, Stated::default(), Stated::default()).proration_choices;
        let said: Vec<_> = choices
            .iter()
            .map(|c| {
                let example = (c.example.paid_days, c.example.of_days);
                let less = (
                    c.joiner_paid_less_in.as_slice(),
                    c.leaver_paid_less_in.as_slice(),
                );
                (c.proration, c.offered, less, example)
            })
            .collect();
        let none: &[i64] = &[];
        assert_eq!(
            said,
            [
                (Proration::CalendarDays, true, (none, none), (16, 31)),
                (Proration::DayBasis, false, (none, none), (16, 30)),
                (Proration::DaysBeforeJoining, false, (none, none), (16, 31)),
            ]
        );
        // By the days of the month a day is the same day.
        let calendar = answer(None, CALENDAR, CALENDAR).proration_choices;
        assert!(calendar[1].joiner_paid_less_in.is_empty());
    }

    #[test]
    fn a_silent_group_shows_the_days_before_joining_as_the_company_does() {
        let company = Stated {
            joiner_difference: Some(JoinerDifference::OwnLines),
            ..Stated::default()
        };
        let group = answer(Some(Uuid::from_u128(7)), Stated::default(), company);
        assert_eq!(group.joiner_difference, JoinerDifference::OwnLines);
        assert!(group.joiner_difference_inherited);
        let built_in = answer(None, Stated::default(), Stated::default());
        assert_eq!(built_in.joiner_difference, JoinerDifference::InPay);
    }

    /// T-0280 S7.
    #[test]
    fn a_silent_group_shows_annual_leave_as_the_company_does() {
        let company = Stated {
            paid_leave_difference: Some(PaidLeaveDifference::OwnLines),
            ..Stated::default()
        };
        let group = answer(Some(Uuid::from_u128(7)), Stated::default(), company);
        assert_eq!(group.paid_leave_difference, PaidLeaveDifference::OwnLines);
        assert!(group.paid_leave_difference_inherited);
        let stated = Stated {
            paid_leave_difference: Some(PaidLeaveDifference::InPay),
            ..Stated::default()
        };
        let group = answer(Some(Uuid::from_u128(7)), stated, company);
        assert_eq!(group.paid_leave_difference, PaidLeaveDifference::InPay);
        assert!(!group.paid_leave_difference_inherited && group.joiner_difference_inherited);
        let built_in = answer(None, Stated::default(), Stated::default());
        assert_eq!(built_in.paid_leave_difference, PaidLeaveDifference::InPay);
    }

    #[test]
    fn the_audit_row_names_every_value() {
        assert_eq!(
            CALENDAR.as_json(),
            json!({"day_basis": "CALENDAR_DAYS", "proration": "DAY_BASIS", "joiner_difference": null,
                "paid_leave_difference": null, "salary_change_in_month": null})
        );
        assert_eq!(
            Stated::default().as_json(),
            json!({"day_basis": null, "proration": null, "joiner_difference": null, "paid_leave_difference": null, "salary_change_in_month": null})
        );
    }
}
