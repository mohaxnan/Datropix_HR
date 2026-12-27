//! Payroll calculation settings (card T-0251 S1, migration 0114): choices that were fixed in the code, as a company
//! default with an optional value per pay group.
//!
//! - Two settings today, the day rules of a run ([`crate::calc::DayRules`]): the day basis (what the monthly wage is
//!   divided by for the wage of a day) and the proration (how a month worked in part is paid). The built-in values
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

use crate::calc::{DayBasis, DayRules, Proration};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, invalid, query_failed};

pub const CALCULATION_SETTINGS_UPDATED: Action = Action::new("payroll.calculation_setting.update");

/// 400 detail code (fields `day_basis`, `proration`): a value the settings do not offer (yet).
pub const NOT_OFFERED: &str = "NOT_OFFERED";

/// The day bases a company may choose today (see the module text).
pub const OFFERED_DAY_BASES: &[DayBasis] = &[DayBasis::Days30];
/// The prorations a company may choose today (see the module text).
pub const OFFERED_PRORATIONS: &[Proration] = &[Proration::CalendarDays];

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
}

/// What one scope states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Stated {
    day_basis: Option<DayBasis>,
    proration: Option<Proration>,
}

impl Stated {
    fn of(input: &CalculationSettingsInput) -> Self {
        Stated {
            day_basis: input.day_basis,
            proration: input.proration,
        }
    }

    fn as_json(self, pay_group_id: Option<Uuid>) -> serde_json::Value {
        json!({
            "pay_group_id": pay_group_id,
            "day_basis": self.day_basis,
            "proration": self.proration,
        })
    }
}

fn to_stated(row: &sqlx::postgres::PgRow) -> Result<Stated, sqlx::Error> {
    let day_basis: Option<String> = row.try_get("day_basis")?;
    let proration: Option<String> = row.try_get("proration")?;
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
    })
}

macro_rules! stated_of_scope {
    () => {
        "SELECT day_basis, proration FROM payroll_calculation_settings \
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
    CalculationSettings {
        pay_group_id,
        day_basis: own
            .day_basis
            .or(company.day_basis)
            .unwrap_or(built_in.day_basis),
        day_basis_inherited: own.day_basis.is_none(),
        proration: own
            .proration
            .or(company.proration)
            .unwrap_or(built_in.proration),
        proration_inherited: own.proration.is_none(),
        offered_day_bases: OFFERED_DAY_BASES.to_vec(),
        offered_prorations: OFFERED_PRORATIONS.to_vec(),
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
    caller.require(&mut tx, RUN_READ).await?;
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
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    if let Some(group) = pay_group_id {
        known_group(&mut tx, group).await?;
    }
    let before = stated_for_change(&mut tx, pay_group_id).await?;
    let after = Stated::of(input);
    if after != before {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, day_basis, proration) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT ON CONSTRAINT payroll_calculation_settings_scope \
             DO UPDATE SET day_basis = EXCLUDED.day_basis, proration = EXCLUDED.proration \
             RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .bind(after.day_basis.map(DayBasis::as_db))
        .bind(after.proration.map(Proration::as_db))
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
                before: Some(before.as_json(pay_group_id)),
                after: Some(after.as_json(pay_group_id)),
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
            proration: None,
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
                proration: None,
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
                proration: None,
            });
            let expected = (!OFFERED_DAY_BASES.contains(&value))
                .then(|| vec!["day_basis:NOT_OFFERED".to_owned()]);
            assert_eq!(refused, expected);
        }
        for value in [Proration::CalendarDays, Proration::DayBasis] {
            let refused = code(CalculationSettingsInput {
                day_basis: None,
                proration: Some(value),
            });
            let expected = (!OFFERED_PRORATIONS.contains(&value))
                .then(|| vec!["proration:NOT_OFFERED".to_owned()]);
            assert_eq!(refused, expected);
        }
    }

    #[test]
    fn the_audit_row_names_the_scope_and_both_values() {
        let group = Uuid::from_u128(9);
        assert_eq!(
            CALENDAR.as_json(Some(group)),
            json!({"pay_group_id": group, "day_basis": "CALENDAR_DAYS", "proration": "DAY_BASIS"})
        );
        assert_eq!(
            Stated::default().as_json(None),
            json!({"pay_group_id": null, "day_basis": null, "proration": null})
        );
    }
}
