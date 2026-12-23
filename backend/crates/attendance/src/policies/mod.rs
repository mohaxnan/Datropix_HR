//! Named attendance policies (card T-0237, migration 0066): overtime, excuse, punch correction and (T-0242, migration
//! 0072) punch location, whose rules and per-employee override live in [`crate::punch_location`]. Each kind is
//! an ordered list; a policy covers everybody, or chosen org units (with their sub-units) and employees. When an
//! employee is covered by several policies of a kind, the one with the lowest position wins ([`winner`]).
//!
//! - A kind without any policy behaves as before the policies existed ([`Resolved::Builtin`]): overtime paid at
//!   the legal rate, no limits, no conditions. The first list or create of a kind writes that default as a real
//!   policy ([`manage`]), so HR sees and changes it.
//! - Overtime money is never below the law (Labor Law Art. 107: the hourly wage plus 50 % of the hourly basic
//!   wage). A multiplier `m` pays the hourly wage plus `(m − 1)` × the hourly basic wage, so 1.5 is the legal
//!   minimum and a lower one is refused ([`LEGAL_MULTIPLIER_BP`]); migration 0066 checks it again.
//! - Readers: overtime requests (limits, conditions), punch corrections (monthly cap, window), payroll (the
//!   premium of the OVERTIME line, [`overtime_premiums`]). Excuse policies are kept and resolved; short
//!   absences read them in slice 2.

pub mod manage;

use std::collections::{HashMap, HashSet};

use db::TenantTx;
use kernel::{AppError, FieldError};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{field_error, query_failed};

/// The legal minimum multiplier of an overtime hour, in basis points: 1.5.
pub const LEGAL_MULTIPLIER_BP: i32 = 15_000;
/// Double pay.
pub const DOUBLE_MULTIPLIER_BP: i32 = 20_000;
/// The highest multiplier a company can set: 5.
pub const MAX_MULTIPLIER_BP: i32 = 50_000;
/// One whole hour's wage, in basis points.
const WHOLE_BP: i32 = 10_000;
/// Policies of one kind a company can have.
pub const MAX_POLICIES: i64 = 200;
/// Org units or employees one policy can name.
pub const MAX_TARGETS: usize = 500;
const MINUTES_A_DAY: i64 = 24 * 60;

// --- kinds and rules ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TimePolicyKind {
    Overtime,
    /// Permission to be away for part of a day (short absence) or a whole day.
    Excuse,
    PunchCorrection,
    /// From where and through which channel an employee may punch himself (T-0242, [`crate::punch_location`]).
    PunchLocation,
}

impl TimePolicyKind {
    pub const ALL: [TimePolicyKind; 4] = [
        TimePolicyKind::Overtime,
        TimePolicyKind::Excuse,
        TimePolicyKind::PunchCorrection,
        TimePolicyKind::PunchLocation,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            TimePolicyKind::Overtime => "OVERTIME",
            TimePolicyKind::Excuse => "EXCUSE",
            TimePolicyKind::PunchCorrection => "PUNCH_CORRECTION",
            TimePolicyKind::PunchLocation => "PUNCH_LOCATION",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.db_value() == value)
    }
}

/// How an overtime hour is paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeRate {
    /// 1.5: the legal minimum.
    Normal,
    /// 2.
    Double,
    /// `multiplier_bp`, at least 1.5.
    Custom,
}

/// Money for overtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OvertimeMoney {
    /// The employee may ask to be paid for overtime.
    pub enabled: bool,
    pub rate: OvertimeRate,
    /// The multiplier in basis points (15000 = 1.5): the hour pays the hourly wage plus (multiplier − 1) × the
    /// hourly basic wage. Sent only with CUSTOM (15000–50000); the answer always has it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub multiplier_bp: Option<i32>,
}

/// Limits of the overtime minutes asked for; at least one is set. Requests that wait count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OvertimeLimits {
    /// 1–1440.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub daily_minutes: Option<i64>,
    /// 1–10080, a week from the company's first day of the week.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub weekly_minutes: Option<i64>,
    /// 1–44640, a calendar month.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_minutes: Option<i64>,
}

/// What must be true of the day before overtime can be asked for. Either one means: only after the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OvertimeConditions {
    /// A check-in and a check-out on the day.
    pub two_punches: bool,
    /// No late, early-leave or missing minutes of the assigned shift on the day.
    pub full_shift: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OvertimeRules {
    pub money: OvertimeMoney,
    /// The employee may ask for time off instead (the balance is not built yet: T-0237 slice 2). How long it can
    /// be used is the company setting `time.overtime_time_off_valid_days`.
    pub time_off_enabled: bool,
    /// Null: no limits.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub limits: Option<OvertimeLimits>,
    pub conditions: OvertimeConditions,
}

impl OvertimeRules {
    /// Before policies: paid at the legal rate, no time off, no limits, no conditions.
    pub const fn builtin() -> Self {
        OvertimeRules {
            money: OvertimeMoney {
                enabled: true,
                rate: OvertimeRate::Normal,
                multiplier_bp: Some(LEGAL_MULTIPLIER_BP),
            },
            time_off_enabled: false,
            limits: None,
            conditions: OvertimeConditions {
                two_punches: false,
                full_shift: false,
            },
        }
    }

    /// The multiplier in basis points, never below the law.
    pub fn multiplier_bp(&self) -> i32 {
        self.money
            .multiplier_bp
            .unwrap_or(LEGAL_MULTIPLIER_BP)
            .max(LEGAL_MULTIPLIER_BP)
    }

    /// The part of the hourly basic wage paid on top of the hourly wage (5000 = 50 %).
    pub fn premium_bp(&self) -> i32 {
        self.multiplier_bp() - WHOLE_BP
    }
}

/// The part of the hourly basic wage paid on top for overtime when no policy says more: 50 %.
pub const LEGAL_PREMIUM_BP: i32 = LEGAL_MULTIPLIER_BP - WHOLE_BP;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExcuseKind {
    FullDay,
    LateArrival,
    EarlyLeave,
    /// Out in the middle of the day and back.
    MidDay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExcuseReasons {
    PersonalAndWork,
    PersonalOnly,
    WorkOnly,
}

impl ExcuseReasons {
    const fn personal(self) -> bool {
        !matches!(self, ExcuseReasons::WorkOnly)
    }

    const fn work(self) -> bool {
        !matches!(self, ExcuseReasons::PersonalOnly)
    }
}

/// Limits for one reason; null = no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExcuseReasonLimits {
    /// 1–100 requests a calendar month.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_requests: Option<i64>,
    /// 1–44640 minutes a calendar month.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_minutes: Option<i64>,
    /// 1–1440 minutes a day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub daily_minutes: Option<i64>,
    /// 0–365: how many days back a request may reach (0 = today and later).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub past_days: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExcuseRules {
    /// At least one, each once.
    pub kinds: Vec<ExcuseKind>,
    pub reasons: ExcuseReasons,
    /// Limits of personal reasons; only when personal reasons are allowed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub personal: Option<ExcuseReasonLimits>,
    /// Limits of work reasons; only when work reasons are allowed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work: Option<ExcuseReasonLimits>,
    /// Late beyond the allowed lateness counts as late from the start of the shift, not only beyond it.
    pub whole_lateness_over_grace: bool,
}

impl ExcuseRules {
    /// Before policies: every kind, both reasons, no limits.
    pub fn builtin() -> Self {
        ExcuseRules {
            kinds: vec![
                ExcuseKind::FullDay,
                ExcuseKind::LateArrival,
                ExcuseKind::EarlyLeave,
                ExcuseKind::MidDay,
            ],
            reasons: ExcuseReasons::PersonalAndWork,
            personal: None,
            work: None,
            whole_lateness_over_grace: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchCorrectionRules {
    /// 1–100 requests for days of one calendar month (waiting and approved count); null = no cap.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_requests: Option<i64>,
    /// 0–365 days after the work day a request can still be sent (0 = on the day); null = no window.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub submit_within_days: Option<i64>,
}

// --- checks of the rules ----------------------------------------------------------------------------

fn in_range(
    problems: &mut Vec<FieldError>,
    field: &str,
    value: Option<i64>,
    (low, high): (i64, i64),
) {
    if value.is_some_and(|value| !(low..=high).contains(&value)) {
        problems.push(field_error(field, "INVALID_VALUE"));
    }
}

/// The rules as they are stored: the multiplier always set. Problems are pushed with their field.
pub(crate) fn checked_overtime(
    rules: &OvertimeRules,
    problems: &mut Vec<FieldError>,
) -> OvertimeRules {
    let mut rules = *rules;
    let multiplier = match rules.money.rate {
        OvertimeRate::Normal => Some(LEGAL_MULTIPLIER_BP),
        OvertimeRate::Double => Some(DOUBLE_MULTIPLIER_BP),
        OvertimeRate::Custom => rules.money.multiplier_bp,
    };
    match (rules.money.rate, rules.money.multiplier_bp, multiplier) {
        (_, _, None) => problems.push(field_error("overtime.money.multiplier_bp", "REQUIRED")),
        (OvertimeRate::Custom, _, Some(m)) if m < LEGAL_MULTIPLIER_BP => problems.push(
            field_error("overtime.money.multiplier_bp", "BELOW_LEGAL_MINIMUM"),
        ),
        (OvertimeRate::Custom, _, Some(m)) if m > MAX_MULTIPLIER_BP => {
            problems.push(field_error("overtime.money.multiplier_bp", "TOO_HIGH"));
        }
        // A fixed rate with another number sent is a mistake of the form, not a choice.
        (OvertimeRate::Normal | OvertimeRate::Double, Some(sent), Some(m)) if sent != m => {
            problems.push(field_error("overtime.money.multiplier_bp", "NOT_THE_RATE"));
        }
        _ => {}
    }
    rules.money.multiplier_bp = multiplier;
    if !rules.money.enabled && !rules.time_off_enabled {
        problems.push(field_error("overtime", "NO_COMPENSATION"));
    }
    if let Some(limits) = rules.limits {
        if limits == OvertimeLimits::default() {
            problems.push(field_error("overtime.limits", "AT_LEAST_ONE"));
        }
        in_range(
            problems,
            "overtime.limits.daily_minutes",
            limits.daily_minutes,
            (1, MINUTES_A_DAY),
        );
        in_range(
            problems,
            "overtime.limits.weekly_minutes",
            limits.weekly_minutes,
            (1, 7 * MINUTES_A_DAY),
        );
        in_range(
            problems,
            "overtime.limits.monthly_minutes",
            limits.monthly_minutes,
            (1, 31 * MINUTES_A_DAY),
        );
    }
    rules
}

pub(crate) fn check_excuse(rules: &ExcuseRules, problems: &mut Vec<FieldError>) {
    let distinct: HashSet<ExcuseKind> = rules.kinds.iter().copied().collect();
    if rules.kinds.is_empty() || distinct.len() != rules.kinds.len() {
        problems.push(field_error("excuse.kinds", "INVALID_VALUE"));
    }
    for (name, allowed, limits) in [
        ("personal", rules.reasons.personal(), rules.personal),
        ("work", rules.reasons.work(), rules.work),
    ] {
        let Some(limits) = limits else { continue };
        if !allowed {
            problems.push(field_error(format!("excuse.{name}"), "REASON_NOT_ALLOWED"));
            continue;
        }
        let field = |part: &str| format!("excuse.{name}.{part}");
        in_range(
            problems,
            &field("monthly_requests"),
            limits.monthly_requests,
            (1, 100),
        );
        in_range(
            problems,
            &field("monthly_minutes"),
            limits.monthly_minutes,
            (1, 31 * MINUTES_A_DAY),
        );
        in_range(
            problems,
            &field("daily_minutes"),
            limits.daily_minutes,
            (1, MINUTES_A_DAY),
        );
        in_range(problems, &field("past_days"), limits.past_days, (0, 365));
    }
}

pub(crate) fn check_punch_correction(rules: &PunchCorrectionRules, problems: &mut Vec<FieldError>) {
    in_range(
        problems,
        "punch_correction.monthly_requests",
        rules.monthly_requests,
        (1, 100),
    );
    in_range(
        problems,
        "punch_correction.submit_within_days",
        rules.submit_within_days,
        (0, 365),
    );
}

// --- resolution -----------------------------------------------------------------------------------

/// One stored policy with whom it covers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PolicyRow {
    pub id: Uuid,
    pub kind: TimePolicyKind,
    pub name: String,
    pub position: i32,
    pub applies_to_all: bool,
    pub org_unit_ids: Vec<Uuid>,
    pub employee_ids: Vec<Uuid>,
    pub rules: Value,
    /// PUNCH_LOCATION only: the policy of everybody no policy covers (T-0242).
    pub is_default: bool,
    pub version: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl PolicyRow {
    fn covers(&self, employee: Uuid, units: &[Uuid]) -> bool {
        self.applies_to_all
            || self.employee_ids.contains(&employee)
            || units.iter().any(|unit| self.org_unit_ids.contains(unit))
    }
}

/// The policy that wins for an employee: the first one, by position, that covers him or one of his units
/// (`units` = his unit followed by every unit above it). `policies` are in position order.
pub(crate) fn winner<'a>(
    policies: &'a [PolicyRow],
    employee: Uuid,
    units: &[Uuid],
) -> Option<&'a PolicyRow> {
    policies
        .iter()
        .find(|policy| policy.covers(employee, units))
}

/// The policy of a kind for one employee.
#[derive(Debug, Clone, PartialEq)]
pub enum Resolved<T> {
    /// The company has no policy of this kind: the behaviour before policies.
    Builtin(T),
    /// The policy that wins.
    Policy { id: Uuid, name: String, rules: T },
    /// The company has policies of this kind, none covers him.
    None,
}

impl<T> Resolved<T> {
    pub fn rules(&self) -> Option<&T> {
        match self {
            Resolved::Builtin(rules) | Resolved::Policy { rules, .. } => Some(rules),
            Resolved::None => None,
        }
    }

    pub fn id(&self) -> Option<Uuid> {
        match self {
            Resolved::Policy { id, .. } => Some(*id),
            _ => None,
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Resolved::Policy { name, .. } => Some(name.as_str()),
            _ => None,
        }
    }
}

fn resolve<T: for<'de> Deserialize<'de>>(
    policies: &[PolicyRow],
    employee: Uuid,
    units: &[Uuid],
    builtin: T,
) -> Result<Resolved<T>, AppError> {
    if policies.is_empty() {
        return Ok(Resolved::Builtin(builtin));
    }
    let Some(policy) = winner(policies, employee, units) else {
        return Ok(Resolved::None);
    };
    let rules = serde_json::from_value(policy.rules.clone()).map_err(|_| {
        tracing::error!(policy = %policy.id, "stored time policy rules do not decode");
        AppError::internal()
    })?;
    Ok(Resolved::Policy {
        id: policy.id,
        name: policy.name.clone(),
        rules,
    })
}

/// The policies of a kind in position order.
pub(crate) async fn load_kind(
    tx: &mut TenantTx,
    kind: TimePolicyKind,
) -> Result<Vec<PolicyRow>, AppError> {
    let rows: Vec<PolicyRecord> = sqlx::query_as(
        "SELECT p.id, p.kind, p.name, p.position, p.applies_to_all, p.rules, p.is_default, p.version, p.created_at, \
                p.updated_at, \
                coalesce(array_agg(t.org_unit_id) FILTER (WHERE t.org_unit_id IS NOT NULL), '{}') AS org_unit_ids, \
                coalesce(array_agg(t.employee_id) FILTER (WHERE t.employee_id IS NOT NULL), '{}') AS employee_ids \
         FROM time_policies p \
         LEFT JOIN time_policy_targets t ON t.tenant_id = p.tenant_id AND t.policy_id = p.id \
         WHERE p.tenant_id = $1 AND p.kind = $2 \
         GROUP BY p.id ORDER BY p.position, p.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read time policies"))?;
    rows.into_iter().map(PolicyRecord::into_row).collect()
}

#[derive(sqlx::FromRow)]
struct PolicyRecord {
    id: Uuid,
    kind: String,
    name: String,
    position: i32,
    applies_to_all: bool,
    rules: Value,
    is_default: bool,
    version: i32,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
    org_unit_ids: Vec<Uuid>,
    employee_ids: Vec<Uuid>,
}

impl PolicyRecord {
    fn into_row(self) -> Result<PolicyRow, AppError> {
        let kind = TimePolicyKind::from_db(&self.kind).ok_or_else(AppError::internal)?;
        Ok(PolicyRow {
            id: self.id,
            kind,
            name: self.name,
            position: self.position,
            applies_to_all: self.applies_to_all,
            org_unit_ids: self.org_unit_ids,
            employee_ids: self.employee_ids,
            rules: self.rules,
            is_default: self.is_default,
            version: self.version,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

/// The unit chain of every employee among `employees` that has a unit.
async fn chains(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError> {
    crate::book::unit_chains(tx, employees).await
}

/// The overtime policy of one employee; `units` = his unit chain.
pub(crate) async fn overtime_for(
    tx: &mut TenantTx,
    employee: Uuid,
    units: &[Uuid],
) -> Result<Resolved<OvertimeRules>, AppError> {
    let policies = load_kind(tx, TimePolicyKind::Overtime).await?;
    resolve(&policies, employee, units, OvertimeRules::builtin())
}

/// The punch-correction policy of one employee.
pub(crate) async fn punch_correction_for(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
) -> Result<Resolved<PunchCorrectionRules>, AppError> {
    let units = chains(tx, std::slice::from_ref(employee)).await?;
    let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let policies = load_kind(tx, TimePolicyKind::PunchCorrection).await?;
    resolve(
        &policies,
        employee.id,
        chain,
        PunchCorrectionRules::default(),
    )
}

/// The part of the hourly basic wage paid on top of the hourly wage for overtime, per employee, from the
/// overtime policy that covers him now (payroll, T-0237). Without a policy: the legal 50 %.
pub async fn overtime_premiums(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
) -> Result<HashMap<Uuid, i32>, AppError> {
    let policies = load_kind(tx, TimePolicyKind::Overtime).await?;
    if policies.is_empty() {
        return Ok(employees.iter().map(|e| (e.id, LEGAL_PREMIUM_BP)).collect());
    }
    let units = chains(tx, employees).await?;
    let mut premiums = HashMap::with_capacity(employees.len());
    for employee in employees {
        let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
        let premium = resolve(&policies, employee.id, chain, OvertimeRules::builtin())?
            .rules()
            .map_or(LEGAL_PREMIUM_BP, OvertimeRules::premium_bp);
        premiums.insert(employee.id, premium);
    }
    Ok(premiums)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(position: i32, all: bool, units: &[Uuid], employees: &[Uuid]) -> PolicyRow {
        let at = chrono::DateTime::from_timestamp(0, 0).unwrap();
        PolicyRow {
            id: Uuid::from_u128(u128::try_from(position).unwrap()),
            kind: TimePolicyKind::Overtime,
            name: format!("P{position}"),
            position,
            applies_to_all: all,
            org_unit_ids: units.to_vec(),
            employee_ids: employees.to_vec(),
            rules: serde_json::to_value(OvertimeRules::builtin()).unwrap(),
            is_default: false,
            version: 1,
            created_at: at,
            updated_at: at,
        }
    }

    #[test]
    fn the_policy_higher_in_the_list_wins() {
        let (me, other) = (Uuid::from_u128(100), Uuid::from_u128(101));
        let (team, division, elsewhere) = (
            Uuid::from_u128(200),
            Uuid::from_u128(201),
            Uuid::from_u128(202),
        );
        // My chain: my team, then the division above it.
        let chain = [team, division];
        let by_division = row(1, false, &[division], &[]);
        let by_name = row(2, false, &[], &[me]);
        let everybody = row(3, true, &[], &[]);
        let other_unit = row(4, false, &[elsewhere], &[other]);
        for (list, expected) in [
            (
                vec![by_division.clone(), by_name.clone(), everybody.clone()],
                Some(1),
            ),
            (
                vec![by_name.clone(), by_division.clone(), everybody.clone()],
                Some(2),
            ),
            (vec![everybody.clone(), by_name.clone()], Some(3)),
            (vec![other_unit.clone(), everybody.clone()], Some(3)),
            (vec![other_unit.clone()], None),
            (vec![], None),
        ] {
            let found = winner(&list, me, &chain).map(|p| p.position);
            assert_eq!(
                found,
                expected,
                "{:?}",
                list.iter().map(|p| p.position).collect::<Vec<_>>()
            );
        }
        // A unit below mine does not cover me; mine covers the people below it.
        assert!(
            winner(
                &[row(1, false, &[team], &[])],
                other,
                &[Uuid::from_u128(300), team]
            )
            .is_some()
        );
        assert!(winner(&[row(1, false, &[Uuid::from_u128(300)], &[])], me, &chain).is_none());
    }

    #[test]
    fn no_policy_of_a_kind_is_the_behaviour_before_policies() {
        let me = Uuid::from_u128(1);
        let resolved = resolve(&[], me, &[], OvertimeRules::builtin()).unwrap();
        assert_eq!(resolved, Resolved::Builtin(OvertimeRules::builtin()));
        // Today's OVERTIME line: the hourly wage + 50 % of the hourly basic wage.
        assert_eq!(OvertimeRules::builtin().premium_bp(), 5_000);
        assert_eq!(LEGAL_PREMIUM_BP, 5_000);
        let nobody = resolve(
            &[row(1, false, &[], &[Uuid::from_u128(9)])],
            me,
            &[],
            OvertimeRules::builtin(),
        );
        assert_eq!(nobody.unwrap(), Resolved::None);
    }

    fn overtime(rate: OvertimeRate, multiplier: Option<i32>) -> OvertimeRules {
        OvertimeRules {
            money: OvertimeMoney {
                enabled: true,
                rate,
                multiplier_bp: multiplier,
            },
            ..OvertimeRules::builtin()
        }
    }

    fn codes(problems: &[FieldError]) -> Vec<(&str, &str)> {
        problems
            .iter()
            .map(|p| (p.field.as_str(), p.code.as_str()))
            .collect()
    }

    #[test]
    fn overtime_is_never_paid_below_the_law() {
        const FIELD: &str = "overtime.money.multiplier_bp";
        for (rate, sent, stored, problem) in [
            (OvertimeRate::Normal, None, Some(15_000), None),
            (OvertimeRate::Double, None, Some(20_000), None),
            (OvertimeRate::Double, Some(20_000), Some(20_000), None),
            (
                OvertimeRate::Normal,
                Some(20_000),
                Some(15_000),
                Some("NOT_THE_RATE"),
            ),
            (OvertimeRate::Custom, Some(25_000), Some(25_000), None),
            (OvertimeRate::Custom, Some(15_000), Some(15_000), None),
            (
                OvertimeRate::Custom,
                Some(14_999),
                Some(14_999),
                Some("BELOW_LEGAL_MINIMUM"),
            ),
            (
                OvertimeRate::Custom,
                Some(10_000),
                Some(10_000),
                Some("BELOW_LEGAL_MINIMUM"),
            ),
            (
                OvertimeRate::Custom,
                Some(50_001),
                Some(50_001),
                Some("TOO_HIGH"),
            ),
            (OvertimeRate::Custom, None, None, Some("REQUIRED")),
        ] {
            let mut problems = Vec::new();
            let checked = checked_overtime(&overtime(rate, sent), &mut problems);
            assert_eq!(checked.money.multiplier_bp, stored, "{rate:?} {sent:?}");
            let expected: Vec<(&str, &str)> =
                problem.map(|code| (FIELD, code)).into_iter().collect();
            assert_eq!(codes(&problems), expected, "{rate:?} {sent:?}");
        }
        // Whatever is stored, the premium paid is never below 50 %.
        assert_eq!(
            overtime(OvertimeRate::Custom, Some(12_000)).premium_bp(),
            5_000
        );
        assert_eq!(
            overtime(OvertimeRate::Double, Some(20_000)).premium_bp(),
            10_000
        );
        assert_eq!(
            overtime(OvertimeRate::Custom, Some(25_000)).premium_bp(),
            15_000
        );
    }

    #[test]
    fn overtime_needs_a_compensation_and_a_limit_when_limits_are_on() {
        let mut nothing = OvertimeRules::builtin();
        nothing.money.enabled = false;
        let mut problems = Vec::new();
        checked_overtime(&nothing, &mut problems);
        assert_eq!(codes(&problems), [("overtime", "NO_COMPENSATION")]);

        let mut time_off = nothing;
        time_off.time_off_enabled = true;
        time_off.limits = Some(OvertimeLimits::default());
        let mut problems = Vec::new();
        checked_overtime(&time_off, &mut problems);
        assert_eq!(codes(&problems), [("overtime.limits", "AT_LEAST_ONE")]);

        time_off.limits = Some(OvertimeLimits {
            daily_minutes: Some(1_441),
            weekly_minutes: Some(600),
            monthly_minutes: None,
        });
        let mut problems = Vec::new();
        checked_overtime(&time_off, &mut problems);
        assert_eq!(
            codes(&problems),
            [("overtime.limits.daily_minutes", "INVALID_VALUE")]
        );
    }

    #[test]
    fn excuse_limits_belong_to_an_allowed_reason() {
        let mut rules = ExcuseRules::builtin();
        let mut problems = Vec::new();
        check_excuse(&rules, &mut problems);
        assert!(problems.is_empty());

        rules.reasons = ExcuseReasons::WorkOnly;
        rules.personal = Some(ExcuseReasonLimits::default());
        rules.work = Some(ExcuseReasonLimits {
            monthly_requests: Some(0),
            past_days: Some(0),
            ..ExcuseReasonLimits::default()
        });
        rules.kinds = vec![ExcuseKind::MidDay, ExcuseKind::MidDay];
        let mut problems = Vec::new();
        check_excuse(&rules, &mut problems);
        assert_eq!(
            codes(&problems),
            [
                ("excuse.kinds", "INVALID_VALUE"),
                ("excuse.personal", "REASON_NOT_ALLOWED"),
                ("excuse.work.monthly_requests", "INVALID_VALUE"),
            ]
        );
    }

    #[test]
    fn punch_correction_limits_are_in_range() {
        let mut problems = Vec::new();
        let rules = PunchCorrectionRules {
            monthly_requests: Some(101),
            submit_within_days: Some(0),
        };
        check_punch_correction(&rules, &mut problems);
        assert_eq!(
            codes(&problems),
            [("punch_correction.monthly_requests", "INVALID_VALUE")]
        );
    }

    #[test]
    fn kinds_match_their_wire_text_and_rules_survive_storage() {
        for kind in TimePolicyKind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.db_value());
            assert_eq!(TimePolicyKind::from_db(kind.db_value()), Some(kind));
        }
        let stored = serde_json::to_value(OvertimeRules::builtin()).unwrap();
        // Migration 0066 checks this path for the legal minimum.
        assert_eq!(stored["money"]["multiplier_bp"], 15_000);
        let back: OvertimeRules = serde_json::from_value(stored).unwrap();
        assert_eq!(back, OvertimeRules::builtin());
    }
}
