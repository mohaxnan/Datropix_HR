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
//! - A run takes the values of its pay group when it is opened (database triggers of 0114, `PayrollRun::day_rules`). The day basis
//!   and the part month follow the choice while the run is open and was never locked (T-0286, migration 0164): [`set`] marks the calculated runs it
//!   reaches, and the next calculation takes what is in force. A run that is sent, or was ever locked, keeps its own, and so do the
//!   other settings in every run. [`CalculationSettings::open_runs`] names the runs a change would reach.
//! - Day bases: 30 days, the days of the calendar, 24 and 26. The law holds beside each ([`crate::calc::DayPrice`]); [`DayCost`] says
//!   where it lowers what a day taken off would cost.
//!
//! - The proration DAYS_BEFORE_JOINING (T-0278 S7) is known and calculated but not offered: ADR-0018 offers no rule that
//!   can pay less than the days of the calendar before the lawyer answers. [`ProrationChoice`] says for every value in
//!   which months it pays less, worked out by the calculation itself.
//!
//! - The proration BY_PARTS (T-0287, migration 0165) counts the worked days apart from the wage of a day ([`WorkedDays`]), and is raised to
//!   the days of the calendar where it gives less. With a day basis of 24 or 26 it is refused ([`PAIR_NOT_OFFERED`]) until it is known
//!   how such a joiner is counted. [`preview`] shows examples before anything is saved.
//!
//! Rights: `payroll.run.read` to read, `payroll.component.manage` to change (the right of the other payroll
//! settings, `tenancy::settings`). Every change is audited with the old and the new value.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, Money};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::calc::{
    DayBasis, DayPrice, DayRules, JoinerDifference, LineKind, PaidLeaveDifference, Proration,
    SalaryChangeInMonth, WorkedDays, counted_share, days_line, paid_share, share_of,
};
use crate::group_rights::{GroupRight, on_group};
use crate::item_base::UNPAID_LEAVE;
use crate::pay_group_people::STALE_VERSION;
use crate::runs::RunStatus;
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, invalid, query_failed};

pub const CALCULATION_SETTINGS_UPDATED: Action = Action::new("payroll.calculation_setting.update");

/// 400 detail code (fields `day_basis`, `proration`, `joiner_difference`, `paid_leave_difference`): a value the settings do not offer (yet).
pub const NOT_OFFERED: &str = "NOT_OFFERED";

/// 400 detail code (field `proration`): BY_PARTS with a day basis of 24 or 26 days, here or in a pay group that follows this scope.
pub const PAIR_NOT_OFFERED: &str = "PAIR_NOT_OFFERED";

/// The day bases a company may choose: all there are.
pub const OFFERED_DAY_BASES: &[DayBasis] = &[
    DayBasis::Days30,
    DayBasis::CalendarDays,
    DayBasis::Days24,
    DayBasis::Days26,
];
/// The prorations a company may choose today (see the module text).
pub const OFFERED_PRORATIONS: &[Proration] = &[Proration::CalendarDays, Proration::ByParts];
/// The ways to count the worked days with BY_PARTS.
pub const OFFERED_WORKED_DAYS: &[WorkedDays] = &[
    WorkedDays::CALENDAR,
    WorkedDays::fixed(24),
    WorkedDays::fixed(26),
    WorkedDays::fixed(30),
];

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
const PRORATIONS: [Proration; 4] = [
    Proration::CalendarDays,
    Proration::DayBasis,
    Proration::DaysBeforeJoining,
    Proration::ByParts,
];

/// Not BY_PARTS with a day of 24 or 26 days ([`PAIR_NOT_OFFERED`]).
fn pair_is_offered(proration: Proration, day_basis: DayBasis) -> bool {
    proration != Proration::ByParts || !matches!(day_basis, DayBasis::Days24 | DayBasis::Days26)
}

/// What a proration means for the pay, so that a screen can say it beside the choice (T-0278 S7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ProrationChoice {
    pub proration: Proration,
    /// It can be chosen today with the `day_basis` of this answer: one of `offered_prorations`, and BY_PARTS not with 24 or 26 days.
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
    fn of(proration: Proration, day_basis: DayBasis, worked_days: WorkedDays) -> Self {
        const MONTH: i64 = 31;
        const JOINED: i64 = 16;
        let rules = DayRules {
            day_basis,
            proration,
            worked_days,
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
            offered: OFFERED_PRORATIONS.contains(&proration)
                && pair_is_offered(proration, day_basis),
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

/// A day basis that can be chosen, with what it means for the price of a day (T-0286).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DayBasisChoice {
    pub day_basis: DayBasis,
    pub day_cost: DayCost,
}

/// What a day costs and gives under a day basis, worked out by the calculation itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DayCost {
    /// Divided by the basis alone, a day taken off would cost more than 1 / 30 of the full wage in some month. The run lowers it to
    /// 1 / 30.
    pub deducted_above_thirtieth: bool,
    /// The lengths of month (28 to 31 days) in which it would.
    pub months: Vec<i64>,
    /// Each length of month, 28 to 31 days.
    pub by_month: Vec<DayDivisors>,
}

/// What the full monthly wage is divided by in a month of one length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DayDivisors {
    pub days_in_month: i64,
    /// By the basis alone.
    pub chosen: i64,
    /// In the run, for a day taken off and for the day of a minute taken off: at least 30.
    pub taken_off: i64,
    /// In the run, for a day added and for the day of an overtime hour: at most 30.
    pub added: i64,
}

impl DayBasisChoice {
    fn of(day_basis: DayBasis) -> Self {
        let by_month: Vec<DayDivisors> = (28..=31)
            .map(|days_in_month| {
                let price = DayPrice {
                    day_basis,
                    days_in_month,
                };
                DayDivisors {
                    days_in_month,
                    chosen: price.chosen(),
                    taken_off: price.taken_off(),
                    added: price.added(),
                }
            })
            .collect();
        let above = by_month.iter().filter(|day| day.chosen < day.taken_off);
        let months: Vec<i64> = above.map(|day| day.days_in_month).collect();
        DayBasisChoice {
            day_basis,
            day_cost: DayCost {
                deducted_above_thirtieth: !months.is_empty(),
                months,
                by_month,
            },
        }
    }
}

/// An open run that was never locked, which a change of these settings reaches (T-0286).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpenRunOfSettings {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub pay_group_id: Uuid,
    pub pay_group_name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group_name_en: Option<String>,
    /// DRAFT or CALCULATED.
    pub status: RunStatus,
    pub is_trial: bool,
    /// A change of `day_basis` here reaches it: false for a run of a group that states its own.
    pub follows_day_basis: bool,
    /// The same for `proration`.
    pub follows_proration: bool,
}

/// The calculation settings of the company or of one pay group, as the next run opened will take them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CalculationSettings {
    /// The pay group these are the settings of; null = the company default.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group_id: Option<Uuid>,
    /// What the monthly wage is divided by for the wage of a day, in the runs opened from now on and in those not sent yet.
    pub day_basis: DayBasis,
    /// `day_basis` is not stated here: a pay group follows the company default, the company the built-in value.
    pub day_basis_inherited: bool,
    /// How a month worked in part is paid, in the runs opened from now on and in those not sent yet.
    pub proration: Proration,
    /// `proration` is not stated here: a pay group follows the company default, the company the built-in value.
    pub proration_inherited: bool,
    /// The day bases that can be chosen; every other value is refused (400 `day_basis` NOT_OFFERED).
    pub offered_day_bases: Vec<DayBasis>,
    /// Every day basis that can be chosen, with what a day costs and gives under it (T-0286). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub day_basis_choices: Vec<DayBasisChoice>,
    /// The runs a change of `day_basis` or `proration` here reaches, the latest month first (T-0286): a calculated one has to be
    /// calculated again. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub open_runs: Vec<OpenRunOfSettings>,
    /// Sent back as `expected_version` (T-0286); 0 while nothing was ever stated here. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub version: i32,
    /// The prorations that can be chosen; every other value is refused (400 `proration` NOT_OFFERED).
    pub offered_prorations: Vec<Proration>,
    /// With `proration` BY_PARTS: how the worked days of a part month are counted; the calendar otherwise. Inherited with the proration
    /// (T-0287). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub worked_days: WorkedDays,
    /// The values of `worked_days` that can be chosen (T-0287). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub offered_worked_days: Vec<WorkedDays>,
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
    /// One of `offered_worked_days`, only with `proration` BY_PARTS (T-0287); null = the calendar.
    pub worked_days: Option<WorkedDays>,
    /// One of `offered_joiner_differences`, or null (T-0278 S7).
    pub joiner_difference: Option<JoinerDifference>,
    /// One of `offered_paid_leave_differences`, or null (T-0280 S7).
    pub paid_leave_difference: Option<PaidLeaveDifference>,
    /// One of `offered_salary_changes_in_month`, or null (T-0280 S7).
    pub salary_change_in_month: Option<SalaryChangeInMonth>,
    /// The `version` that was read: 409 STALE_VERSION when somebody changed the settings since (T-0286). Left out = not checked.
    pub expected_version: Option<i32>,
}

/// What one scope states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Stated {
    day_basis: Option<DayBasis>,
    proration: Option<Proration>,
    /// Part of `proration`: the calendar without BY_PARTS.
    worked_days: WorkedDays,
    joiner_difference: Option<JoinerDifference>,
    paid_leave_difference: Option<PaidLeaveDifference>,
    salary_change_in_month: Option<SalaryChangeInMonth>,
}

impl Stated {
    fn of(input: &CalculationSettingsInput) -> Self {
        Stated {
            day_basis: input.day_basis,
            proration: input.proration,
            worked_days: input.worked_days.unwrap_or_default(),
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
            "worked_days": self.worked_days.as_db(),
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
        worked_days: WorkedDays::from_db(row.try_get("worked_days")?),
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
        "SELECT day_basis, proration, worked_days, joiner_difference, paid_leave_difference, salary_change_in_month, version \
         FROM payroll_calculation_settings \
         WHERE tenant_id = $1 AND pay_group_id IS NOT DISTINCT FROM $2"
    };
}

const STATED_OF_SCOPE: &str = stated_of_scope!();
const STATED_OF_SCOPE_FOR_CHANGE: &str = concat!(stated_of_scope!(), " FOR UPDATE");

/// What a scope states, and the version of its row; 0 without one.
type Versioned = (Stated, i32);

fn decode(row: Option<sqlx::postgres::PgRow>) -> Result<Versioned, AppError> {
    row.as_ref()
        .map(|row| Ok((to_stated(row)?, row.try_get("version")?)))
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(query_failed("decode calculation settings"))
}

/// What the scope states (`None` = the company); nothing when it has no row.
async fn stated(tx: &mut TenantTx, pay_group_id: Option<Uuid>) -> Result<Versioned, AppError> {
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
) -> Result<Versioned, AppError> {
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
    // Of the scope that states the proration, as the database takes them for a run.
    let worked_days = if own.proration.is_some() {
        own.worked_days
    } else {
        company.worked_days
    };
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
        day_basis_choices: OFFERED_DAY_BASES
            .iter()
            .map(|basis| DayBasisChoice::of(*basis))
            .collect(),
        open_runs: Vec::new(),
        version: 0,
        offered_prorations: OFFERED_PRORATIONS.to_vec(),
        worked_days,
        offered_worked_days: OFFERED_WORKED_DAYS.to_vec(),
        proration_choices: PRORATIONS
            .map(|proration| ProrationChoice::of(proration, day_basis, worked_days))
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
    let (company, company_version) = stated(tx, None).await?;
    let (own, version) = match pay_group_id {
        Some(group) => stated(tx, Some(group)).await?,
        None => (company, company_version),
    };
    Ok(CalculationSettings {
        version,
        ..answer(pay_group_id, own, company)
    })
}

/// [`read`] with the runs a change reaches, for the page.
async fn shown(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
) -> Result<CalculationSettings, AppError> {
    let settings = read(tx, pay_group_id).await?;
    Ok(CalculationSettings {
        open_runs: open_runs(tx, pay_group_id).await?,
        ..settings
    })
}

async fn open_runs(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
) -> Result<Vec<OpenRunOfSettings>, AppError> {
    let rows = sqlx::query(
        "SELECT r.id, to_char(r.period_start, 'YYYY-MM') AS month, r.status, r.is_trial, r.pay_group_id, g.name_ar, g.name_en, \
           ($2::uuid IS NOT NULL OR s.day_basis IS NULL) AS follows_day_basis, \
           ($2::uuid IS NOT NULL OR s.proration IS NULL) AS follows_proration \
         FROM payroll_runs r \
         JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id AND g.id = r.pay_group_id \
         LEFT JOIN payroll_calculation_settings s ON s.tenant_id = r.tenant_id AND s.pay_group_id = r.pay_group_id \
         WHERE r.tenant_id = $1 AND ($2::uuid IS NULL OR r.pay_group_id = $2) \
           AND r.status IN ('DRAFT', 'CALCULATED') AND r.reopen_count = 0 \
           AND ($2::uuid IS NOT NULL OR s.day_basis IS NULL OR s.proration IS NULL) \
         ORDER BY r.period_start DESC, g.name_ar, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the open runs of calculation settings"))?;
    let of_row = |row: &sqlx::postgres::PgRow| -> Result<OpenRunOfSettings, sqlx::Error> {
        let status: String = row.try_get("status")?;
        Ok(OpenRunOfSettings {
            run_id: row.try_get("id")?,
            month: row.try_get("month")?,
            pay_group_id: row.try_get("pay_group_id")?,
            pay_group_name_ar: row.try_get("name_ar")?,
            pay_group_name_en: row.try_get("name_en")?,
            status: RunStatus::from_db(&status)
                .ok_or_else(|| sqlx::Error::Decode("unknown run status".into()))?,
            is_trial: row.try_get("is_trial")?,
            follows_day_basis: row.try_get("follows_day_basis")?,
            follows_proration: row.try_get("follows_proration")?,
        })
    };
    rows.iter()
        .map(of_row)
        .collect::<Result<_, _>>()
        .map_err(query_failed("decode the open runs of calculation settings"))
}

/// The open runs that were never locked and have another day basis or part month than is in force now: a calculated one
/// has to be calculated again, which takes them ([`crate::runs::months_of`]); one that was not calculated has them at once.
/// `only`: of this run alone.
async fn reach_open_runs(tx: &mut TenantTx, only: Option<Uuid>) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_runs r SET \
           day_basis = CASE WHEN r.status = 'DRAFT' THEN now.day_basis ELSE r.day_basis END, \
           proration = CASE WHEN r.status = 'DRAFT' THEN now.proration ELSE r.proration END, \
           worked_days = CASE WHEN r.status = 'DRAFT' THEN now.worked_days ELSE r.worked_days END, \
           needs_recalculation = r.needs_recalculation OR r.status = 'CALCULATED' \
         FROM (SELECT o.id, COALESCE(g.day_basis, c.day_basis, $2) AS day_basis, COALESCE(g.proration, c.proration, $3) AS proration, \
                      CASE WHEN g.proration IS NULL THEN c.worked_days ELSE g.worked_days END AS worked_days \
               FROM payroll_runs o \
               LEFT JOIN payroll_calculation_settings g ON g.tenant_id = o.tenant_id AND g.pay_group_id = o.pay_group_id \
               LEFT JOIN payroll_calculation_settings c ON c.tenant_id = o.tenant_id AND c.pay_group_id IS NULL \
               WHERE o.tenant_id = $1 AND o.status IN ('DRAFT', 'CALCULATED') AND ($4::uuid IS NULL OR o.id = $4)) AS now \
         WHERE r.tenant_id = $1 AND r.id = now.id AND r.status IN ('DRAFT', 'CALCULATED') AND r.reopen_count = 0 \
           AND (r.day_basis, r.proration, r.worked_days) IS DISTINCT FROM (now.day_basis, now.proration, now.worked_days)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(DayBasis::default().as_db())
    .bind(Proration::default().as_db())
    .bind(only)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark the open runs of calculation settings"))?;
    Ok(())
}

/// A sent run that came back is open again: a day basis or part month that was changed while it was sent reaches it now (q1100-2).
/// [`one_change_at_a_time`] comes before the row of the run is held, so that no change falls between the two.
pub(crate) async fn reach_returned_run(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    reach_open_runs(tx, Some(run_id)).await
}

/// The changes of one company wait for each other, whatever scope they are of: what a group states and what it follows are checked
/// together ([`refuse_pairs`]), and two changes at once would not see each other (q0165-1).
pub(crate) async fn one_change_at_a_time(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.calculation_settings:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("wait for another change of calculation settings"))?;
    Ok(())
}

/// 400 [`PAIR_NOT_OFFERED`] when the company or one of its pay groups has BY_PARTS with 24 or 26 days now.
async fn refuse_pairs(tx: &mut TenantTx) -> Result<(), AppError> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_calculation_settings s \
           LEFT JOIN payroll_calculation_settings c ON c.tenant_id = s.tenant_id AND c.pay_group_id IS NULL \
           WHERE s.tenant_id = $1 AND COALESCE(s.proration, c.proration) = 'BY_PARTS' \
             AND COALESCE(s.day_basis, c.day_basis) IN ('DAYS_24', 'DAYS_26'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check the calculation settings together"))?;
    if found {
        return Err(invalid("proration", PAIR_NOT_OFFERED));
    }
    Ok(())
}

fn stale() -> AppError {
    conflict(
        "Somebody changed the calculation settings since you read them. Read them again.",
        "expected_version",
        STALE_VERSION,
    )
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
        worked_days: settings.worked_days,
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
    if let Some(days) = input.worked_days
        && !(OFFERED_WORKED_DAYS.contains(&days)
            && (input.proration == Some(Proration::ByParts) || days == WorkedDays::CALENDAR))
    {
        return Err(invalid("worked_days", NOT_OFFERED));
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
    let settings = shown(&mut tx, pay_group_id).await?;
    tx.commit().await?;
    Ok(settings)
}

/// Needs `payroll.component.manage`. What the company (`pay_group_id` None) or one pay group states from now on;
/// it replaces what was stated. The runs opened after it take it; of the open ones only the day basis and the part month change, and
/// only before they are sent. 404 unknown pay group; 400 `day_basis` / `proration` [`NOT_OFFERED`]; 409 `expected_version`
/// [`STALE_VERSION`]. Audited with the old and the new value when something changed.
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
    one_change_at_a_time(&mut tx).await?;
    let (before, version) = stated_for_change(&mut tx, pay_group_id).await?;
    if input.expected_version.is_some_and(|read| read != version) {
        return Err(stale());
    }
    let after = Stated::of(input);
    if after != before {
        // Two first changes of a scope have no row to wait for each other at: the second finds another version and is refused.
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, day_basis, proration, joiner_difference, \
               paid_leave_difference, salary_change_in_month, worked_days) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $9) \
             ON CONFLICT ON CONSTRAINT payroll_calculation_settings_scope \
             DO UPDATE SET day_basis = EXCLUDED.day_basis, proration = EXCLUDED.proration, \
               worked_days = EXCLUDED.worked_days, \
               joiner_difference = EXCLUDED.joiner_difference, \
               paid_leave_difference = EXCLUDED.paid_leave_difference, \
               salary_change_in_month = EXCLUDED.salary_change_in_month, \
               version = payroll_calculation_settings.version + 1 \
             WHERE payroll_calculation_settings.version = $8 \
             RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .bind(after.day_basis.map(DayBasis::as_db))
        .bind(after.proration.map(Proration::as_db))
        .bind(after.joiner_difference.map(JoinerDifference::as_db))
        .bind(after.paid_leave_difference.map(PaidLeaveDifference::as_db))
        .bind(after.salary_change_in_month.map(SalaryChangeInMonth::as_db))
        .bind(version)
        .bind(after.worked_days.as_db())
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("write calculation settings"))?;
        let id = id.ok_or_else(stale)?;
        refuse_pairs(&mut tx).await?;
        reach_open_runs(&mut tx, None).await?;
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
    let settings = shown(&mut tx, pay_group_id).await?;
    tx.commit().await?;
    Ok(settings)
}

/// What to work out examples for; nothing of it is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CalculationPreviewInput {
    /// The pay group whose page asks, for the right of somebody who sees only his groups; left out = the company's page.
    pub pay_group_id: Option<Uuid>,
    /// One of `offered_day_bases`.
    pub day_basis: DayBasis,
    /// One of `offered_prorations`.
    pub proration: Proration,
    /// One of `offered_worked_days`, only with BY_PARTS; null = the calendar.
    pub worked_days: Option<WorkedDays>,
    /// Halalas: the full monthly wage of the example, above 0 and at most 100,000,000.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 100_000_000))]
    pub monthly_wage: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PreviewCase {
    /// Joined on `day`.
    Joiner,
    /// `day` is his last day.
    Leaver,
    /// One day of unpaid leave in a full month.
    UnpaidLeave,
    FullMonth,
}

/// What one example is paid: the calculation of a run, without social insurance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PreviewExample {
    pub case: PreviewCase,
    pub month_days: i64,
    /// The day of the month he joined or his last day; null without one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub day: Option<i64>,
    /// Days of the calendar in his employment.
    pub employed_days: i64,
    pub paid: Money,
    /// By the days of the calendar, the built-in way.
    pub by_calendar: Money,
    /// The choice alone gives less; the run pays `by_calendar`.
    pub raised: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CalculationPreview {
    /// Months of 28, 30 and 31 days.
    pub examples: Vec<PreviewExample>,
}

/// Needs `payroll.run.read`, or a role in the group of `pay_group_id`. Examples of what these choices pay; it saves nothing. 400 `day_basis` / `proration` / `worked_days`
/// [`NOT_OFFERED`], `proration` [`PAIR_NOT_OFFERED`], `monthly_wage` RANGE.
pub async fn preview(
    module: &Payroll,
    caller: &Caller<'_>,
    input: &CalculationPreviewInput,
) -> Result<CalculationPreview, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match input.pay_group_id {
        Some(group) => {
            on_group(&mut tx, caller, GroupRight::View, group).await?;
            known_group(&mut tx, group).await?;
        }
        None => caller.require(&mut tx, RUN_READ).await?,
    }
    tx.commit().await?;
    offered(&CalculationSettingsInput {
        day_basis: Some(input.day_basis),
        proration: Some(input.proration),
        worked_days: input.worked_days,
        ..CalculationSettingsInput::default()
    })?;
    if !pair_is_offered(input.proration, input.day_basis) {
        return Err(invalid("proration", PAIR_NOT_OFFERED));
    }
    if !(1..=100_000_000).contains(&input.monthly_wage) {
        return Err(invalid("monthly_wage", "RANGE"));
    }
    let rules = DayRules {
        day_basis: input.day_basis,
        proration: input.proration,
        worked_days: input.worked_days.unwrap_or_default(),
        ..DayRules::default()
    };
    let examples = [28, 30, 31]
        .into_iter()
        .flat_map(|month_days| examples_of(rules, input.monthly_wage, month_days))
        .collect();
    Ok(CalculationPreview { examples })
}

fn examples_of(rules: DayRules, wage: i64, month_days: i64) -> Vec<PreviewExample> {
    let part = |case, day, before, employed| {
        let by = |rules| share_of(wage, paid_share(rules, month_days, before, employed));
        let (counted, of) = counted_share(rules, month_days, before, employed);
        PreviewExample {
            case,
            month_days,
            day,
            employed_days: employed,
            paid: Money::from_halalas(by(rules)),
            by_calendar: Money::from_halalas(by(DayRules::default())),
            raised: counted * month_days < employed * of,
        }
    };
    let mut examples = vec![part(PreviewCase::FullMonth, None, 0, month_days)];
    for day in [2, 16, month_days] {
        let employed = month_days - day + 1;
        examples.push(part(PreviewCase::Joiner, Some(day), day - 1, employed));
    }
    for day in [1, 15, month_days - 1] {
        examples.push(part(PreviewCase::Leaver, Some(day), 0, day));
    }
    let without = |rules: DayRules| {
        let price = rules.day_price(month_days);
        let day = days_line(UNPAID_LEAVE, LineKind::Deduction, wage, 1, price);
        Money::from_halalas(wage - day.amount)
    };
    examples.push(PreviewExample {
        case: PreviewCase::UnpaidLeave,
        month_days,
        day: None,
        employed_days: month_days,
        paid: without(rules),
        by_calendar: without(DayRules::default()),
        raised: false,
    });
    examples
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALENDAR: Stated = Stated {
        day_basis: Some(DayBasis::CalendarDays),
        proration: Some(Proration::DayBasis),
        worked_days: WorkedDays::CALENDAR,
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

    /// T-0286: the page says beside each day basis in which months a day off would cost more than 1 / 30, and what the run does.
    #[test]
    fn a_day_basis_says_where_the_law_lowers_a_day_taken_off() {
        let said: Vec<_> = answer(None, Stated::default(), Stated::default())
            .day_basis_choices
            .into_iter()
            .map(|choice| {
                let cost = choice.day_cost;
                let day = |day: DayDivisors| (day.chosen, day.taken_off, day.added);
                let (shortest, longest) = (cost.by_month[0], cost.by_month[3]);
                assert_eq!((shortest.days_in_month, longest.days_in_month), (28, 31));
                assert_eq!(cost.deducted_above_thirtieth, !cost.months.is_empty());
                (choice.day_basis, cost.months, day(shortest), day(longest))
            })
            .collect();
        let every = vec![28, 29, 30, 31];
        assert_eq!(
            said,
            [
                (DayBasis::Days30, vec![], (30, 30, 30), (30, 30, 30)),
                (
                    DayBasis::CalendarDays,
                    vec![28, 29],
                    (28, 30, 28),
                    (31, 31, 30)
                ),
                (DayBasis::Days24, every.clone(), (24, 30, 24), (24, 30, 24)),
                (DayBasis::Days26, every, (26, 30, 26), (26, 30, 26)),
            ]
        );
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
                (Proration::ByParts, true, (none, none), (16, 30)),
            ]
        );
        // By the days of the month a day is the same day.
        let calendar = answer(None, CALENDAR, CALENDAR).proration_choices;
        assert!(calendar[1].joiner_paid_less_in.is_empty());
        // q1134-2: BY_PARTS is refused beside 24 and 26 days, so it is not offered there; what the company may choose alone stays.
        for (day_basis, by_parts) in [
            (DayBasis::CalendarDays, true),
            (DayBasis::Days24, false),
            (DayBasis::Days26, false),
        ] {
            let stated = Stated {
                day_basis: Some(day_basis),
                ..Stated::default()
            };
            let offered = answer(None, stated, stated).proration_choices;
            let offered: Vec<bool> = offered.iter().map(|choice| choice.offered).collect();
            assert_eq!(offered, [true, false, false, by_parts], "{day_basis:?}");
        }
    }

    /// T-0287: the worked days come from the scope that states the proration, and are only stated with BY_PARTS.
    #[test]
    fn worked_days_belong_to_the_proration_they_were_stated_with() {
        let by_parts = Stated {
            proration: Some(Proration::ByParts),
            worked_days: WorkedDays::fixed(26),
            ..Stated::default()
        };
        let group = |own| answer(Some(Uuid::from_u128(7)), own, by_parts).worked_days;
        assert_eq!(group(Stated::default()), WorkedDays::fixed(26));
        let calendar = Stated {
            proration: Some(Proration::CalendarDays),
            ..Stated::default()
        };
        assert_eq!(group(calendar), WorkedDays::CALENDAR);
        let input = |proration, worked_days| CalculationSettingsInput {
            proration,
            worked_days,
            ..CalculationSettingsInput::default()
        };
        let by_parts = Some(Proration::ByParts);
        for days in OFFERED_WORKED_DAYS {
            assert!(offered(&input(by_parts, Some(*days))).is_ok());
        }
        assert!(offered(&input(by_parts, None)).is_ok());
        for refused in [
            input(by_parts, Some(WorkedDays::fixed(25))),
            input(None, Some(WorkedDays::fixed(30))),
            input(
                by_parts,
                Some(WorkedDays {
                    by: crate::calc::CountedBy::Calendar,
                    days: Some(30),
                }),
            ),
            input(
                by_parts,
                Some(WorkedDays {
                    by: crate::calc::CountedBy::Fixed,
                    days: None,
                }),
            ),
        ] {
            assert!(offered(&refused).is_err(), "{refused:?}");
        }
    }

    /// T-0287, acceptance: the preview gives what the run pays for the same case.
    #[test]
    fn the_preview_pays_what_the_run_pays() {
        for day_basis in [DayBasis::Days30, DayBasis::CalendarDays] {
            for worked_days in OFFERED_WORKED_DAYS {
                let rules = DayRules {
                    day_basis,
                    proration: Proration::ByParts,
                    worked_days: *worked_days,
                    ..DayRules::default()
                };
                for month_days in [28, 30, 31] {
                    for example in examples_of(rules, 741_137, month_days) {
                        let before = match (example.case, example.day) {
                            (PreviewCase::Joiner, Some(day)) => day - 1,
                            _ => 0,
                        };
                        let run = |rules| {
                            let employed = example.employed_days;
                            let mut month =
                                crate::saved_amounts::person(month_days, before, employed);
                            (month.housing, month.other) = (0, 0);
                            month.recurring = Vec::new();
                            month.rules = rules;
                            month.unpaid_leave_days =
                                i64::from(example.case == PreviewCase::UnpaidLeave);
                            Money::from_halalas(crate::calc::calculate(&month).net)
                        };
                        assert_eq!(example.paid, run(rules), "{rules:?} {example:?}");
                        assert_eq!(example.by_calendar, run(DayRules::default()));
                        assert!(example.paid >= example.by_calendar, "{rules:?} {example:?}");
                        assert!(example.paid.halalas() <= 741_137);
                    }
                }
            }
        }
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
            json!({"day_basis": "CALENDAR_DAYS", "proration": "DAY_BASIS", "worked_days": null, "joiner_difference": null,
                "paid_leave_difference": null, "salary_change_in_month": null})
        );
        assert_eq!(
            Stated::default().as_json(),
            json!({"day_basis": null, "proration": null, "worked_days": null, "joiner_difference": null, "paid_leave_difference": null, "salary_change_in_month": null})
        );
    }
}
