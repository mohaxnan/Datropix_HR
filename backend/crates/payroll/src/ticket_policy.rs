//! The annual ticket policy of the company (T-0282, migration 0133): who gets a travel ticket, when it is paid, and what it
//! costs per nationality.
//!
//! - An approved ticket request takes its amount from it ([`crate::tickets`], T-0297); [`rule`] is what they read.
//! - One policy per company. Nothing saved yet = version 0, no time of payment chosen, no family, no cost.
//! - **Costs.** The list has every nationality of an active employee, and every one that has a cost. A nationality without a
//!   cost has none (null), which is not a cost of 0.
//! - One version for policy and costs: two people who save follow each other, and the second reads first (409).
//!
//! Rights: read `payroll.run.read`, change `payroll.component.manage`, as the pay items. Audited with the old and the new value.

use std::collections::BTreeMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, Money};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::pay_group_people::STALE_VERSION;
use crate::salary::may_change_allowances;
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, invalid, query_failed};

pub const TICKET_POLICY_UPDATED: Action = Action::new("payroll.ticket_policy.update");
pub const TICKET_COST_UPDATED: Action = Action::new("payroll.ticket_policy.update_cost");

/// Most family members a policy may include (migration 0133 CHECK).
pub const MAX_FAMILY_MEMBERS: i32 = 10;
/// Highest cost of a ticket, in halalas (migration 0133 CHECK).
const MAX_COST: i64 = 1_000_000_000;

/// When a ticket is paid. YEARLY: one request every calendar year. BY_CONTRACT: as the contract of the employee says; no ticket can be
/// asked for with it yet (409 TICKET_BY_CONTRACT_OPEN).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TicketPayment {
    Yearly,
    ByContract,
}

impl TicketPayment {
    const fn db_value(self) -> &'static str {
        match self {
            TicketPayment::Yearly => "YEARLY",
            TicketPayment::ByContract => "BY_CONTRACT",
        }
    }

    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "YEARLY" => Ok(TicketPayment::Yearly),
            "BY_CONTRACT" => Ok(TicketPayment::ByContract),
            _ => Err(sqlx::Error::Decode("unknown time of a ticket".into())),
        }
    }
}

/// What a ticket costs for the employees of one nationality.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TicketCost {
    /// ISO 3166-1 alpha-3 code.
    pub nationality: String,
    /// Active employees of this nationality; 0 when only a cost is left of it.
    pub employee_count: i64,
    /// The cost of one ticket; null = not written, which is not a cost of 0.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
}

/// The annual ticket policy of the company (T-0282). An approved ticket request takes its amount from it (T-0297). BY_CONTRACT: no
/// ticket can be asked for yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TicketPolicy {
    /// Of the policy and its costs together; sent back as `expected_version`. 0 = nothing was ever saved.
    pub version: i32,
    /// Null = not chosen yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pays: Option<TicketPayment>,
    /// Family members get a ticket too.
    pub includes_family: bool,
    /// 1-10 with family, 0 without.
    pub max_family_members: i32,
    /// Every nationality of an active employee, and every one with a cost; most employees first.
    pub costs: Vec<TicketCost>,
    /// The caller may change them.
    pub may_change: bool,
}

/// The policy from now on. The costs stay as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TicketPolicyInput {
    pub pays: TicketPayment,
    pub includes_family: bool,
    /// 1-10 with family; without, 0 is stored whatever is sent.
    pub max_family_members: i32,
    /// The `version` the caller read.
    pub expected_version: i32,
}

/// The cost of a ticket for one nationality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TicketCostInput {
    /// 0 to 10,000,000 SAR; null empties it: no cost is written any more, which is not a cost of 0. An
    /// approved request keeps its amount; one that still waits has none until a cost is written.
    // Without the field it is a mistake, not an emptying.
    #[serde(deserialize_with = "Option::deserialize")]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// The `version` of the policy the caller read.
    pub expected_version: i32,
}

/// What stands on the company's row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Stored {
    pays: Option<TicketPayment>,
    includes_family: bool,
    max_family_members: i32,
}

impl Stored {
    fn as_json(self) -> serde_json::Value {
        json!({
            "pays": self.pays,
            "includes_family": self.includes_family,
            "max_family_members": self.max_family_members,
        })
    }
}

fn decode(row: &sqlx::postgres::PgRow) -> Result<(Uuid, Stored, i32), sqlx::Error> {
    let pays: Option<String> = row.try_get("pays")?;
    let members: i16 = row.try_get("max_family_members")?;
    let stored = Stored {
        pays: pays.as_deref().map(TicketPayment::from_db).transpose()?,
        includes_family: row.try_get("includes_family")?,
        max_family_members: i32::from(members),
    };
    Ok((row.try_get("id")?, stored, row.try_get("version")?))
}

/// What the policy says for tickets of people of some nationalities.
#[derive(Debug, Clone, Default)]
pub(crate) struct TicketRule {
    pub pays: Option<TicketPayment>,
    /// 0 without family.
    pub max_family_members: i32,
    pub version: i32,
    /// Halalas, by nationality; a nationality without a cost is missing.
    pub costs: BTreeMap<String, i64>,
}

/// The policy with every cost, for [`crate::tickets`]; nothing saved yet reads as no time of payment.
pub(crate) async fn rule(tx: &mut TenantTx) -> Result<TicketRule, AppError> {
    let policy = read(tx, false).await?;
    Ok(TicketRule {
        pays: policy.pays,
        max_family_members: policy.max_family_members,
        version: policy.version,
        costs: policy
            .costs
            .into_iter()
            .filter_map(|cost| Some((cost.nationality, cost.amount?.halalas())))
            .collect(),
    })
}

async fn read(tx: &mut TenantTx, may_change: bool) -> Result<TicketPolicy, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let row = sqlx::query(
        "SELECT id, pays, includes_family, max_family_members, version FROM payroll_ticket_policies WHERE tenant_id = $1",
    )
    .bind(tenant)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the ticket policy"))?;
    let (stored, version) = match row {
        None => (Stored::default(), 0),
        Some(row) => {
            let (_, stored, version) =
                decode(&row).map_err(query_failed("decode the ticket policy"))?;
            (stored, version)
        }
    };
    let amounts: Vec<(String, i64)> =
        sqlx::query_as("SELECT nationality, amount FROM payroll_ticket_costs WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read the ticket costs"))?;
    let employees = people::directory::active_by_nationality(tx).await?;
    Ok(TicketPolicy {
        version,
        pays: stored.pays,
        includes_family: stored.includes_family,
        max_family_members: stored.max_family_members,
        costs: merged(employees, amounts),
        may_change,
    })
}

fn merged(employees: Vec<(String, i64)>, amounts: Vec<(String, i64)>) -> Vec<TicketCost> {
    let mut all: BTreeMap<String, (i64, Option<Money>)> = employees
        .into_iter()
        .map(|(nationality, count)| (nationality, (count, None)))
        .collect();
    for (nationality, amount) in amounts {
        all.entry(nationality).or_default().1 = Some(Money::from_halalas(amount));
    }
    let mut costs: Vec<TicketCost> = all
        .into_iter()
        .map(|(nationality, (employee_count, amount))| TicketCost {
            nationality,
            employee_count,
            amount,
        })
        .collect();
    // Stable: the same number stays in the order of the codes.
    costs.sort_by_key(|cost| std::cmp::Reverse(cost.employee_count));
    costs
}

/// The company's row, made when it is missing and locked until the transaction ends, so two people saving follow each other.
/// 409 when it is not the version the caller read.
async fn hold(tx: &mut TenantTx, expected_version: i32) -> Result<(Uuid, Stored), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "INSERT INTO payroll_ticket_policies (tenant_id) VALUES ($1) ON CONFLICT (tenant_id) DO NOTHING",
    )
    .bind(tenant)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("open the ticket policy"))?;
    let row = sqlx::query(
        "SELECT id, pays, includes_family, max_family_members, version FROM payroll_ticket_policies \
         WHERE tenant_id = $1 FOR UPDATE",
    )
    .bind(tenant)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("lock the ticket policy"))?;
    let (id, stored, version) = decode(&row).map_err(query_failed("decode the ticket policy"))?;
    if version != expected_version {
        return Err(conflict(
            "Somebody changed the ticket policy since you read it. Read it again.",
            "expected_version",
            STALE_VERSION,
        ));
    }
    Ok((id, stored))
}

async fn begin_change(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    Ok(tx)
}

/// Needs `payroll.run.read`.
pub async fn get(module: &Payroll, caller: &Caller<'_>) -> Result<TicketPolicy, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let may_change = may_change_allowances(&mut tx, caller).await?;
    let policy = read(&mut tx, may_change).await?;
    tx.commit().await?;
    Ok(policy)
}

/// Needs `payroll.component.manage`. 400 `max_family_members` OUT_OF_RANGE (1-10 with family); 409 `expected_version`
/// STALE_VERSION. Without family 0 members are stored. Audited with the old and the new values; the same again changes nothing.
pub async fn set(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TicketPolicyInput,
) -> Result<TicketPolicy, AppError> {
    let mut tx = begin_change(module, caller).await?;
    if input.includes_family && !(1..=MAX_FAMILY_MEMBERS).contains(&input.max_family_members) {
        return Err(invalid("max_family_members", "OUT_OF_RANGE"));
    }
    let (id, before) = hold(&mut tx, input.expected_version).await?;
    let after = Stored {
        pays: Some(input.pays),
        includes_family: input.includes_family,
        max_family_members: if input.includes_family {
            input.max_family_members
        } else {
            0
        },
    };
    if after != before {
        sqlx::query(
            "UPDATE payroll_ticket_policies SET pays = $2, includes_family = $3, max_family_members = $4, \
             version = version + 1 WHERE tenant_id = $1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(input.pays.db_value())
        .bind(after.includes_family)
        .bind(after.max_family_members)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("save the ticket policy"))?;
        let values = (before.as_json(), after.as_json());
        record(&mut tx, caller, meta, TICKET_POLICY_UPDATED, id, values).await?;
    }
    let policy = read(&mut tx, true).await?;
    tx.commit().await?;
    Ok(policy)
}

/// Needs `payroll.component.manage`. 404 for a code that is no country; 400 `amount` OUT_OF_RANGE; 409 `expected_version`
/// STALE_VERSION. Without an amount the cost is taken away (T-0290, migration 0192). Audited with the old and the new cost; the same
/// again changes nothing.
pub async fn set_cost(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    nationality: &str,
    input: &TicketCostInput,
) -> Result<TicketPolicy, AppError> {
    let mut tx = begin_change(module, caller).await?;
    if !people::countries::is_known_country(nationality) {
        return Err(AppError::not_found());
    }
    let after = input.amount.map(Money::halalas);
    if after.is_some_and(|amount| !(0..=MAX_COST).contains(&amount)) {
        return Err(invalid("amount", "OUT_OF_RANGE"));
    }
    let (id, _) = hold(&mut tx, input.expected_version).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let before: Option<i64> = sqlx::query_scalar(
        "SELECT amount FROM payroll_ticket_costs WHERE tenant_id = $1 AND nationality = $2",
    )
    .bind(tenant)
    .bind(nationality)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read a ticket cost"))?;
    if before != after {
        let save = match after {
            Some(amount) => sqlx::query(
                "INSERT INTO payroll_ticket_costs (tenant_id, nationality, amount) VALUES ($1, $2, $3) \
                 ON CONFLICT (tenant_id, nationality) DO UPDATE SET amount = EXCLUDED.amount",
            )
            .bind(tenant)
            .bind(nationality)
            .bind(amount),
            None => sqlx::query(
                "DELETE FROM payroll_ticket_costs WHERE tenant_id = $1 AND nationality = $2",
            )
            .bind(tenant)
            .bind(nationality),
        };
        save.execute(&mut *tx)
            .await
            .map_err(query_failed("save a ticket cost"))?;
        sqlx::query(
            "UPDATE payroll_ticket_policies SET version = version + 1 WHERE tenant_id = $1",
        )
        .bind(tenant)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("raise the version of the ticket policy"))?;
        // Only after: the audit drops what is the same on both sides, and then nobody knows which cost.
        let values = (
            json!({"amount": before}),
            json!({"nationality": nationality, "amount": after}),
        );
        record(&mut tx, caller, meta, TICKET_COST_UPDATED, id, values).await?;
    }
    let policy = read(&mut tx, true).await?;
    tx.commit().await?;
    Ok(policy)
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (serde_json::Value, serde_json::Value),
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "payroll_ticket_policy",
            entity_id: Some(id),
            before: Some(before),
            after: Some(after),
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nationality_without_a_cost_has_none_and_one_without_people_stays() {
        let code = |nationality: &str, number| (nationality.to_owned(), number);
        let costs = merged(
            vec![code("EGY", 2), code("IND", 5), code("SAU", 2)],
            vec![code("SAU", 0), code("PHL", 90_000)],
        );
        let shown: Vec<_> = costs
            .iter()
            .map(|cost| {
                let amount = cost.amount.map(Money::halalas);
                (cost.nationality.as_str(), cost.employee_count, amount)
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("IND", 5, None),
                ("EGY", 2, None),
                ("SAU", 2, Some(0)),
                ("PHL", 0, Some(90_000)),
            ]
        );
    }

    #[test]
    fn the_time_is_stored_as_it_is_sent() {
        for pays in [TicketPayment::Yearly, TicketPayment::ByContract] {
            assert_eq!(json!(pays), pays.db_value());
            assert_eq!(TicketPayment::from_db(pays.db_value()).unwrap(), pays);
        }
        assert!(TicketPayment::from_db("MONTHLY").is_err());
    }
}
