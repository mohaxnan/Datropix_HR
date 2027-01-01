//! The loan policy of one legal entity (T-0280 S4c, migration 0137): the largest loan as a number of wages, the wage that number
//! counts, and one active loan or several.
//!
//! - An entity states a value or not. What it states wins; the rest follows the company (`loans.*` in `tenancy::settings`), so an
//!   entity nobody edited reads the company's. The company's own values are changed with the other company settings.
//! - "No limit" (0 wages) is a value of the company only: an entity states 1 to 25 or follows the company.
//! - Every other rule of the policy (amounts, installments, service, probation, consent) is the company's.
//! - A request reads the policy of the employee's legal entity of that day ([`of_entity`]). A loan that was asked for keeps its
//!   terms, whatever changes later: the policy, or the entity of the employee.
//!
//! Rights: as the company's loan policy, and `loans.loan.manage` given for one legal entity reaches that entity
//! ([`PolicyRights`]). Every change is audited.

use access::{Caller, Grants, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tenancy::settings::{
    self, LOANS_MAX_WAGE_MULTIPLE_RANGE, LoanPolicy, SettingGroup, SettingRights,
};
use uuid::Uuid;

use crate::{LOAN_MANAGE, Loans, conflict, invalid, query_failed};

pub const ENTITY_POLICY_UPDATED: Action = Action::new("loans.entity_policy.update");

/// The wage the largest loan is a number of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanWageBasis {
    /// Basic + housing + other allowances of the contract.
    FullWage,
    BasicWage,
}

impl LoanWageBasis {
    const fn db_value(self) -> &'static str {
        match self {
            LoanWageBasis::FullWage => "FULL_WAGE",
            LoanWageBasis::BasicWage => "BASIC_WAGE",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [LoanWageBasis::FullWage, LoanWageBasis::BasicWage]
            .into_iter()
            .find(|basis| basis.db_value() == value)
    }

    const fn of(basis: settings::LoanWageBasis) -> Self {
        match basis {
            settings::LoanWageBasis::Full => LoanWageBasis::FullWage,
            settings::LoanWageBasis::Basic => LoanWageBasis::BasicWage,
        }
    }

    const fn of_settings(self) -> settings::LoanWageBasis {
        match self {
            LoanWageBasis::FullWage => settings::LoanWageBasis::Full,
            LoanWageBasis::BasicWage => settings::LoanWageBasis::Basic,
        }
    }
}

/// The loan policy as a request of this legal entity reads it, or the company's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanScopePolicy {
    /// Null: the company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_entity_id: Option<Uuid>,
    /// The largest loan as a number of monthly wages, 1 to 25; 0 = no limit (only when the company has none).
    pub max_wage_multiple: i64,
    /// The entity does not state it: it follows the company. False for the company.
    pub max_wage_multiple_inherited: bool,
    pub wage_basis: LoanWageBasis,
    pub wage_basis_inherited: bool,
    /// No new loan while one is open. False: several at a time.
    pub one_active: bool,
    pub one_active_inherited: bool,
    /// Sent back as `expected_version`; 0 = nobody edited this entity yet. Null for the company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub version: Option<i32>,
    pub may_change: bool,
}

/// What the legal entity states from now on, all of it: a value that is null or left out follows the company.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanEntityPolicyInput {
    /// The `version` that was read.
    pub expected_version: i32,
    /// 1 to 25.
    #[serde(default)]
    pub max_wage_multiple: Option<i32>,
    #[serde(default)]
    pub wage_basis: Option<LoanWageBasis>,
    #[serde(default)]
    pub one_active: Option<bool>,
}

/// A legal entity whose loan settings the caller may read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPolicyEntity {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    /// It states something of its own, of the policy or of a type of loan.
    pub edited: bool,
    pub may_change: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPolicyEntityList {
    /// By English name.
    pub items: Vec<LoanPolicyEntity>,
    /// The caller may read the company's own values too.
    pub reads_company: bool,
}

// --- rights --------------------------------------------------------------------------------------

/// What the caller may do with the loan settings, of the company and of one legal entity.
pub(crate) struct PolicyRights {
    settings: SettingRights,
    manage: Grants,
}

impl PolicyRights {
    pub(crate) async fn of(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Self, AppError> {
        Ok(PolicyRights {
            settings: SettingRights::of(tx, caller).await?,
            // No denial is logged: who holds nothing may still read the list of types.
            manage: caller
                .access
                .grants(tx, &caller.principal, LOAN_MANAGE)
                .await?,
        })
    }

    /// `None` = the company.
    pub(crate) fn can_change(&self, caller: &Caller<'_>, entity: Option<Uuid>) -> bool {
        self.settings.can_change(SettingGroup::Loans)
            || entity.is_some_and(|id| {
                self.manage
                    .covers(&caller.principal, &Target::LegalEntity(id))
            })
    }

    pub(crate) fn can_read(&self, caller: &Caller<'_>, entity: Option<Uuid>) -> bool {
        self.settings.can_read(SettingGroup::Loans) || self.can_change(caller, entity)
    }
}

/// 403 for who may not; the refusal is logged as every other.
async fn refuse(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    entity: Option<Uuid>,
) -> Result<(), AppError> {
    let target = entity.map_or(Target::Tenant, Target::LegalEntity);
    caller.require_for(tx, LOAN_MANAGE, &target).await?;
    Ok(())
}

/// A transaction that may change the loan settings of `entity`, one change of a company at a time. 404 unknown entity.
pub(crate) async fn begin_entity_change(
    module: &Loans,
    caller: &Caller<'_>,
    entity: Uuid,
) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let rights = PolicyRights::of(&mut tx, caller).await?;
    if !rights.can_change(caller, Some(entity)) {
        refuse(&mut tx, caller, Some(entity)).await?;
    }
    known(&mut tx, entity).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('loans.types:' || $1::text, 0))")
        .bind(tx.tenant().tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock loan settings"))?;
    Ok(tx)
}

/// 404 for a legal entity the company does not have.
pub(crate) async fn known(tx: &mut TenantTx, entity: Uuid) -> Result<(), AppError> {
    let names = tenancy::legal_entities::names(tx).await?;
    if names.iter().any(|(id, ..)| *id == entity) {
        Ok(())
    } else {
        Err(AppError::not_found())
    }
}

/// 409 `expected_version` STALE_VERSION.
pub(crate) fn same_version(now: i32, expected: i32) -> Result<(), AppError> {
    if now == expected {
        return Ok(());
    }
    Err(conflict(
        "Somebody else changed these settings. Read them again.",
        "expected_version",
        "STALE_VERSION",
    ))
}

// --- what is stated -------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Stated {
    max_wage_multiple: Option<i32>,
    wage_basis: Option<LoanWageBasis>,
    one_active: Option<bool>,
}

impl Stated {
    /// The company's policy with what the entity states in its place.
    fn over(self, company: LoanPolicy) -> LoanPolicy {
        LoanPolicy {
            max_wage_multiple: self
                .max_wage_multiple
                .map_or(company.max_wage_multiple, i64::from),
            wage_basis: self
                .wage_basis
                .map_or(company.wage_basis, LoanWageBasis::of_settings),
            one_active: self.one_active.unwrap_or(company.one_active),
            ..company
        }
    }

    fn shown(self, entity: Uuid) -> serde_json::Value {
        json!({
            "legal_entity_id": entity, "max_wage_multiple": self.max_wage_multiple,
            "wage_basis": self.wage_basis, "one_active": self.one_active,
        })
    }
}

/// What the entity states, and the version of its row (0 = none).
async fn stated(tx: &mut TenantTx, entity: Uuid) -> Result<(Stated, i32), AppError> {
    type Row = (Option<i32>, Option<String>, Option<bool>, i32);
    let row: Option<Row> = sqlx::query_as(
        "SELECT max_wage_multiple, wage_basis, one_active, version FROM loan_entity_policies \
         WHERE tenant_id = $1 AND legal_entity_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the loan policy of a legal entity"))?;
    let Some((max_wage_multiple, basis, one_active, version)) = row else {
        return Ok((Stated::default(), 0));
    };
    let wage_basis = basis
        .map(|value| LoanWageBasis::from_db(&value).ok_or_else(AppError::internal))
        .transpose()?;
    let stated = Stated {
        max_wage_multiple,
        wage_basis,
        one_active,
    };
    Ok((stated, version))
}

/// The loan policy for somebody of this legal entity.
pub(crate) async fn of_entity(tx: &mut TenantTx, entity: Uuid) -> Result<LoanPolicy, AppError> {
    let company = settings::loan_policy(tx).await?;
    Ok(stated(tx, entity).await?.0.over(company))
}

async fn read(
    tx: &mut TenantTx,
    entity: Option<Uuid>,
    may_change: bool,
) -> Result<LoanScopePolicy, AppError> {
    let company = settings::loan_policy(tx).await?;
    let own = match entity {
        Some(id) => Some(stated(tx, id).await?),
        None => None,
    };
    let policy = own.map_or(company, |(own, _)| own.over(company));
    let inherited = |is: fn(&Stated) -> bool| own.is_some_and(|(own, _)| is(&own));
    Ok(LoanScopePolicy {
        legal_entity_id: entity,
        max_wage_multiple: policy.max_wage_multiple,
        max_wage_multiple_inherited: inherited(|own| own.max_wage_multiple.is_none()),
        wage_basis: LoanWageBasis::of(policy.wage_basis),
        wage_basis_inherited: inherited(|own| own.wage_basis.is_none()),
        one_active: policy.one_active,
        one_active_inherited: inherited(|own| own.one_active.is_none()),
        version: own.map(|(_, version)| version),
        may_change,
    })
}

// --- services -------------------------------------------------------------------------------------

/// The legal entities whose loan settings the caller may read. 403 when he may read none and not the company's either.
pub async fn entities(
    module: &Loans,
    caller: &Caller<'_>,
) -> Result<LoanPolicyEntityList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let rights = PolicyRights::of(&mut tx, caller).await?;
    let edited: Vec<Uuid> = sqlx::query_scalar(
        "SELECT legal_entity_id FROM loan_entity_policies WHERE tenant_id = $1 \
           AND num_nonnulls(max_wage_multiple, wage_basis, one_active) > 0 \
         UNION SELECT legal_entity_id FROM loan_type_entities WHERE tenant_id = $1 \
           AND num_nonnulls(stopped, default_payout) > 0",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list legal entities with loan settings"))?;
    let items: Vec<LoanPolicyEntity> = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .filter(|(id, ..)| rights.can_read(caller, Some(*id)))
        .map(|(id, name_ar, name_en)| LoanPolicyEntity {
            edited: edited.contains(&id),
            may_change: rights.can_change(caller, Some(id)),
            id,
            name_ar,
            name_en,
        })
        .collect();
    let reads_company = rights.can_read(caller, None);
    if items.is_empty() && !reads_company {
        refuse(&mut tx, caller, None).await?;
    }
    tx.commit().await?;
    Ok(LoanPolicyEntityList {
        items,
        reads_company,
    })
}

/// The company's policy (`entity` None) or that of one legal entity. 404 unknown entity.
pub async fn get(
    module: &Loans,
    caller: &Caller<'_>,
    entity: Option<Uuid>,
) -> Result<LoanScopePolicy, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let rights = PolicyRights::of(&mut tx, caller).await?;
    if !rights.can_read(caller, entity) {
        refuse(&mut tx, caller, entity).await?;
    }
    if let Some(id) = entity {
        known(&mut tx, id).await?;
    }
    let found = read(&mut tx, entity, rights.can_change(caller, entity)).await?;
    tx.commit().await?;
    Ok(found)
}

/// What the entity states from now on; no loan that was asked for changes. 404 unknown entity; 400 `max_wage_multiple`
/// OUT_OF_RANGE; 409 `expected_version` STALE_VERSION. Audited when something changed.
pub async fn set(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    entity: Uuid,
    input: &LoanEntityPolicyInput,
) -> Result<LoanScopePolicy, AppError> {
    let mut tx = begin_entity_change(module, caller, entity).await?;
    let (_, most) = LOANS_MAX_WAGE_MULTIPLE_RANGE;
    if input
        .max_wage_multiple
        .is_some_and(|wages| !(1..=most).contains(&i64::from(wages)))
    {
        return Err(invalid("max_wage_multiple", "OUT_OF_RANGE"));
    }
    let (before, version) = stated(&mut tx, entity).await?;
    same_version(version, input.expected_version)?;
    let after = Stated {
        max_wage_multiple: input.max_wage_multiple,
        wage_basis: input.wage_basis,
        one_active: input.one_active,
    };
    if after != before {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO loan_entity_policies (tenant_id, legal_entity_id, max_wage_multiple, wage_basis, one_active) \
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT ON CONSTRAINT loan_entity_policies_scope \
             DO UPDATE SET max_wage_multiple = EXCLUDED.max_wage_multiple, wage_basis = EXCLUDED.wage_basis, \
               one_active = EXCLUDED.one_active RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(entity)
        .bind(after.max_wage_multiple)
        .bind(after.wage_basis.map(LoanWageBasis::db_value))
        .bind(after.one_active)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("write the loan policy of a legal entity"))?;
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: ENTITY_POLICY_UPDATED,
                entity_type: "loan_entity_policy",
                entity_id: Some(id),
                before: Some(before.shown(entity)),
                after: Some(after.shown(entity)),
            },
        )
        .await?;
    }
    let found = read(&mut tx, Some(entity), true).await?;
    tx.commit().await?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entity_states_a_value_or_follows_the_company() {
        let company = LoanPolicy {
            max_wage_multiple: 0,
            one_active: true,
            min_service_months: 6,
            ..LoanPolicy::default()
        };
        assert_eq!(Stated::default().over(company), company);
        let own = Stated {
            max_wage_multiple: Some(3),
            wage_basis: Some(LoanWageBasis::BasicWage),
            one_active: Some(false),
        };
        let wanted = LoanPolicy {
            max_wage_multiple: 3,
            wage_basis: settings::LoanWageBasis::Basic,
            one_active: false,
            ..company
        };
        assert_eq!(own.over(company), wanted);
    }
}
