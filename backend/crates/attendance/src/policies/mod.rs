//! Named attendance policies (card T-0237, migration 0066): overtime, excuse, punch correction and (T-0242, migration
//! 0072) punch location, whose rules and per-employee override live in [`crate::punch_location`]. Each kind is
//! an ordered list; a policy covers everybody, or chosen org units (with their sub-units), employee groups
//! (slice 2, migration 0111: whoever the group's rules name on the date asked about) and employees. When an employee is covered by several
//! policies of a kind, the one with the lowest position wins ([`winner`]); [`conflicts`] names those employees.
//!
//! - A kind without any policy behaves as before the policies existed ([`Resolved::Builtin`]): overtime paid at
//!   the legal rate, no limits, no conditions. The first list or create of a kind writes that default as a real
//!   policy ([`manage`]), so HR sees and changes it.
//! - Overtime money is never below the law (Labor Law Art. 107: the hourly wage plus 50 % of the hourly basic
//!   wage). A multiplier `m` pays the hourly wage plus `(m − 1)` × the hourly basic wage, so 1.5 is the legal
//!   minimum and a lower one is refused ([`LEGAL_MULTIPLIER_BP`]); migration 0066 checks it again.
//! - Readers: overtime requests (limits, conditions), punch corrections (monthly cap, window), payroll (the
//!   premium of the OVERTIME line, [`overtime_premiums`]), short absences (the excuse policy: kinds, reasons and
//!   the limits of each reason, [`excuse_for`] + [`excuse_verdict`]), and the day computation (lateness beyond the
//!   grace counted whole, [`whole_lateness`]: from the day the rule is for, so days before it stay as they were).

pub mod manage;

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, FieldError};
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
/// Org units, employees or groups one policy can name (each).
pub const MAX_TARGETS: usize = 500;
/// Employees a conflict report lists; the count is always whole.
pub const MAX_CONFLICTS_LISTED: usize = 200;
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

/// Why he asks to be away: the excuse policy limits each separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExcuseReasonKind {
    #[default]
    Personal,
    Work,
}

impl ExcuseReasonKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExcuseReasonKind::Personal => "PERSONAL",
            ExcuseReasonKind::Work => "WORK",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [ExcuseReasonKind::Personal, ExcuseReasonKind::Work]
            .into_iter()
            .find(|kind| kind.db_value() == value)
    }
}

impl ExcuseKind {
    pub const ALL: [ExcuseKind; 4] = [
        ExcuseKind::FullDay,
        ExcuseKind::LateArrival,
        ExcuseKind::EarlyLeave,
        ExcuseKind::MidDay,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            ExcuseKind::FullDay => "FULL_DAY",
            ExcuseKind::LateArrival => "LATE_ARRIVAL",
            ExcuseKind::EarlyLeave => "EARLY_LEAVE",
            ExcuseKind::MidDay => "MID_DAY",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.db_value() == value)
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
    /// Late beyond the allowed lateness (the grace of the shift) counts as late from the start of the shift, not
    /// only beyond it, also when the shift says otherwise. False: each shift's own rule. It counts on the days from
    /// `whole_lateness_from`.
    pub whole_lateness_over_grace: bool,
    /// The first work day `whole_lateness_over_grace` counts on. Left out when it is switched on: today; when it
    /// was on already: the day it has. An earlier day is accepted while no attendance sheet with a day from it on
    /// is confirmed (409 SHEET_CONFIRMED). In an answer: null while the switch is off, and on a policy that was
    /// switched on before the rule had an effect: it counts nothing until the policy is saved again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole_lateness_from: Option<CivilDate>,
    /// The earlier times the switch was on: days in them stay counted that way. Written by the server; what is
    /// sent is not read. Not sent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub whole_lateness_before: Vec<WholeLatenessPeriod>,
}

/// Days on which a policy counted the whole lateness, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WholeLatenessPeriod {
    pub from: CivilDate,
    pub to: CivilDate,
}

/// Earlier times a policy keeps; the oldest go first.
const MAX_LATENESS_PERIODS: usize = 50;
/// How far from today `whole_lateness_from` may be, in days.
const MAX_LATENESS_DAYS: i64 = 366;

impl ExcuseRules {
    /// The limits of one reason; None = that reason has none. Whether the reason is allowed: [`excuse_verdict`].
    pub fn limits_of(&self, reason: ExcuseReasonKind) -> Option<ExcuseReasonLimits> {
        match reason {
            ExcuseReasonKind::Personal => self.personal,
            ExcuseReasonKind::Work => self.work,
        }
    }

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
            whole_lateness_from: None,
            whole_lateness_before: Vec::new(),
        }
    }

    /// Lateness beyond the grace counts whole on `date`.
    pub fn whole_lateness_on(&self, date: NaiveDate) -> bool {
        let on = self.whole_lateness_over_grace
            && self
                .whole_lateness_from
                .is_some_and(|from| from.as_naive() <= date);
        on || self
            .whole_lateness_before
            .iter()
            .any(|one| one.from.as_naive() <= date && date <= one.to.as_naive())
    }

    /// These rules as they are stored after `before`: the day the whole lateness counts from, and the times it
    /// counted before. With them the past days whose lateness changes, when there are any: the first and the last.
    pub(crate) fn dated(
        &self,
        before: Option<&ExcuseRules>,
        today: NaiveDate,
    ) -> Result<(ExcuseRules, Option<(NaiveDate, NaiveDate)>), FieldError> {
        let was = before
            .filter(|rules| rules.whole_lateness_over_grace)
            .and_then(|rules| rules.whole_lateness_from)
            .map(|day| day.as_naive());
        let mut periods: Vec<(NaiveDate, NaiveDate)> = before
            .map_or(&[][..], |rules| &rules.whole_lateness_before)
            .iter()
            .map(|one| (one.from.as_naive(), one.to.as_naive()))
            .collect();
        let yesterday = today.pred_opt().unwrap_or(today);
        let (from, changed) = if self.whole_lateness_over_grace {
            let asked = self.whole_lateness_from.map(|day| day.as_naive());
            if asked.is_some_and(|day| (day - today).num_days().abs() > MAX_LATENESS_DAYS)
                && asked != was
            {
                return Err(field_error("excuse.whole_lateness_from", "INVALID_VALUE"));
            }
            let from = asked.or(was).unwrap_or(today);
            periods.retain(|(first, _)| *first < from);
            for (_, last) in &mut periods {
                *last = (*last).min(from.pred_opt().unwrap_or(from));
            }
            let changed = match was {
                None => (from, yesterday),
                Some(was) => {
                    let end = was.max(from).pred_opt().unwrap_or(from);
                    (was.min(from), end.min(yesterday))
                }
            };
            (Some(from), changed)
        } else {
            if let Some(was) = was.filter(|was| *was < today) {
                periods.push((was, yesterday));
            }
            (None, (today, yesterday))
        };
        periods.drain(..periods.len().saturating_sub(MAX_LATENESS_PERIODS));
        let rules = ExcuseRules {
            whole_lateness_from: from.map(CivilDate::from_naive),
            whole_lateness_before: periods
                .into_iter()
                .map(|(from, to)| WholeLatenessPeriod {
                    from: CivilDate::from_naive(from),
                    to: CivilDate::from_naive(to),
                })
                .collect(),
            ..self.clone()
        };
        Ok((rules, (changed.0 <= changed.1).then_some(changed)))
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
    /// The employee groups it names (migration 0111).
    pub group_ids: Vec<Uuid>,
    /// The members of those groups on the date [`load_kind`] was asked about (membership is never stored).
    pub group_members: HashSet<Uuid>,
    pub rules: Value,
    /// PUNCH_LOCATION only: the policy of everybody no policy covers (T-0242).
    pub is_default: bool,
    pub version: i32,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl PolicyRow {
    pub(crate) fn covers(&self, employee: Uuid, units: &[Uuid]) -> bool {
        self.applies_to_all
            || self.employee_ids.contains(&employee)
            || self.group_members.contains(&employee)
            || units.iter().any(|unit| self.org_unit_ids.contains(unit))
    }
}

/// The policy that wins for an employee: the first one, by position, that covers him, a group he is in or one of
/// his units (`units` = his unit followed by every unit above it). `policies` are in position order.
pub(crate) fn winner<'a>(
    policies: &'a [PolicyRow],
    employee: Uuid,
    units: &[Uuid],
) -> Option<&'a PolicyRow> {
    policies
        .iter()
        .find(|policy| policy.covers(employee, units))
}

/// An employee more than one policy of a kind names: only the highest one applies to him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TimePolicyConflict {
    pub employee_id: Uuid,
    /// The policy that applies to him: the highest in the list that covers him.
    pub winner_policy_id: Uuid,
    /// The other policies that name him (by org unit, group or as an employee), in position order. They do not
    /// apply to him. A policy for everybody below the winner is not listed: it is the rule for everybody else.
    pub other_policy_ids: Vec<Uuid>,
}

/// The employees among `people` (id + unit chain) that more than one policy names, by employee id. A policy for
/// everybody counts only as the winner: below a policy that names him it is the fallback, not a conflict; above
/// one, the named policy never applies to him, which is what HR must see. `policies` are in position order.
pub(crate) fn conflicts(
    policies: &[PolicyRow],
    people: &[(Uuid, &[Uuid])],
) -> Vec<TimePolicyConflict> {
    let mut found: Vec<TimePolicyConflict> = people
        .iter()
        .filter_map(|(employee, units)| {
            let mut covering = policies
                .iter()
                .filter(|policy| policy.covers(*employee, units));
            let winner = covering.next()?;
            let others: Vec<Uuid> = covering
                .filter(|policy| !policy.applies_to_all)
                .map(|policy| policy.id)
                .collect();
            let conflict = TimePolicyConflict {
                employee_id: *employee,
                winner_policy_id: winner.id,
                other_policy_ids: others,
            };
            (!conflict.other_policy_ids.is_empty()).then_some(conflict)
        })
        .collect();
    found.sort_by_key(|conflict| conflict.employee_id);
    found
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
    on: NaiveDate,
) -> Result<Vec<PolicyRow>, AppError> {
    load_kind_for(tx, kind, None, on).await
}

/// [`load_kind`] when only one employee is asked about: the groups are read for him alone, so
/// [`PolicyRow::group_members`] holds nobody else.
pub(crate) async fn load_kind_for(
    tx: &mut TenantTx,
    kind: TimePolicyKind,
    only: Option<Uuid>,
    on: NaiveDate,
) -> Result<Vec<PolicyRow>, AppError> {
    let rows: Vec<PolicyRecord> = sqlx::query_as(
        "SELECT p.id, p.kind, p.name, p.position, p.applies_to_all, p.rules, p.is_default, p.version, p.created_at, \
                p.updated_at, \
                coalesce(array_agg(t.org_unit_id) FILTER (WHERE t.org_unit_id IS NOT NULL), '{}') AS org_unit_ids, \
                coalesce(array_agg(t.employee_id) FILTER (WHERE t.employee_id IS NOT NULL), '{}') AS employee_ids, \
                coalesce(array_agg(t.group_id) FILTER (WHERE t.group_id IS NOT NULL), '{}') AS group_ids \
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
    let mut policies = rows
        .into_iter()
        .map(PolicyRecord::into_row)
        .collect::<Result<Vec<_>, _>>()?;
    fill_group_members(tx, &mut policies, only, on).await?;
    Ok(policies)
}

/// Who is in the groups the policies name on the date `on` (`only`: just that employee): the work day of a
/// request, the last day of a pay month, today for a list. The group's date rules (service months, probation) are
/// judged at `on`; the employee's record and the named people are read as they stand now (people keeps no dated
/// membership). One read of the people for all the groups; none when no policy names a group.
pub(crate) async fn fill_group_members(
    tx: &mut TenantTx,
    policies: &mut [PolicyRow],
    only: Option<Uuid>,
    on: NaiveDate,
) -> Result<(), AppError> {
    let mut groups: Vec<Uuid> = policies
        .iter()
        .flat_map(|policy| policy.group_ids.iter().copied())
        .collect();
    groups.sort_unstable();
    groups.dedup();
    if groups.is_empty() {
        return Ok(());
    }
    let members = people::groups::resolve::resolve(tx, &groups, only, on).await?;
    for policy in policies {
        policy.group_members = policy
            .group_ids
            .iter()
            .filter_map(|group| members.get(group))
            .flat_map(|people| people.iter().map(|(employee, _)| *employee))
            .collect();
    }
    Ok(())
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
    group_ids: Vec<Uuid>,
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
            group_ids: self.group_ids,
            group_members: HashSet::new(),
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
    on: NaiveDate,
) -> Result<Resolved<OvertimeRules>, AppError> {
    let policies = load_kind_for(tx, TimePolicyKind::Overtime, Some(employee), on).await?;
    resolve(&policies, employee, units, OvertimeRules::builtin())
}

/// The excuse policy of one employee for the work day `on` (short absences, slice 2).
pub(crate) async fn excuse_for(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    on: NaiveDate,
) -> Result<Resolved<ExcuseRules>, AppError> {
    let units = chains(tx, std::slice::from_ref(employee)).await?;
    let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let policies = load_kind_for(tx, TimePolicyKind::Excuse, Some(employee.id), on).await?;
    resolve(&policies, employee.id, chain, ExcuseRules::builtin())
}

/// Whose lateness beyond the grace counts whole, and on which days ([`ExcuseRules::whole_lateness_on`]).
#[derive(Debug, Default)]
pub(crate) struct WholeLateness {
    /// The excuse policies with the groups judged at the end of each month, and what their rules say. Empty: no
    /// policy counts it.
    months: HashMap<(i32, u32), Vec<PolicyRow>>,
    rules: HashMap<Uuid, ExcuseRules>,
}

impl WholeLateness {
    /// `units` = the unit chain of the employee.
    pub(crate) fn counts(&self, employee: Uuid, units: &[Uuid], date: NaiveDate) -> bool {
        self.months
            .get(&(date.year(), date.month()))
            .and_then(|policies| winner(policies, employee, units))
            .and_then(|policy| self.rules.get(&policy.id))
            .is_some_and(|rules| rules.whole_lateness_on(date))
    }
}

/// Reads [`WholeLateness`] for the days `from..=to`. Who is in a group a policy names is judged at the end of the
/// month of the day, whatever days are asked for; the policies, their order and the org units are the ones of now.
pub(crate) async fn whole_lateness(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    (from, to): (NaiveDate, NaiveDate),
) -> Result<WholeLateness, AppError> {
    let only = match employees {
        [one] => Some(one.id),
        _ => None,
    };
    let mut found = WholeLateness::default();
    let mut month = from.with_day(1).unwrap_or(from);
    while month <= to {
        let Some(next) = month.checked_add_months(Months::new(1)) else {
            break;
        };
        let last = next.pred_opt().unwrap_or(month);
        // Without a group the policies cover the same people in every month.
        let same = found
            .months
            .values()
            .next()
            .filter(|policies| policies.iter().all(|policy| policy.group_ids.is_empty()))
            .cloned();
        let policies = match same {
            Some(policies) => policies,
            None => load_kind_for(tx, TimePolicyKind::Excuse, only, last).await?,
        };
        if found.months.is_empty() {
            for policy in &policies {
                let rules: ExcuseRules =
                    serde_json::from_value(policy.rules.clone()).map_err(|_| {
                        tracing::error!(policy = %policy.id, "stored time policy rules do not decode");
                        AppError::internal()
                    })?;
                found.rules.insert(policy.id, rules);
            }
            let counted = |rules: &ExcuseRules| {
                rules.whole_lateness_over_grace || !rules.whole_lateness_before.is_empty()
            };
            if !found.rules.values().any(counted) {
                return Ok(WholeLateness::default());
            }
        }
        found.months.insert((month.year(), month.month()), policies);
        month = next;
    }
    Ok(found)
}

// --- the excuse policy read by a request ------------------------------------------------------------

/// What one request asks of the excuse policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExcuseAsk {
    pub kind: ExcuseKind,
    pub reason: ExcuseReasonKind,
    pub minutes: i64,
    /// How many days before today the work day is (0 = today or later).
    pub days_back: i64,
}

/// What the employee already has of the same reason, waiting or approved, without this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExcuseUsage {
    /// Requests for days of the calendar month of the work day.
    pub month_requests: i64,
    pub month_minutes: i64,
    /// Minutes on the work day itself.
    pub day_minutes: i64,
}

/// Why the excuse policy refuses a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExcusePolicyProblem {
    /// The company has excuse policies and none covers him.
    NoPolicy,
    /// His policy does not allow this kind (late arrival, early leave, middle of the day).
    KindNotAllowed,
    /// His policy does not allow this reason (personal / work).
    ReasonNotAllowed,
    /// The work day is further back than the policy lets a request of this reason reach.
    TooFarBack,
    /// More minutes on the day than the policy allows for this reason.
    OverDailyMinutes,
    /// More requests in the month than the policy allows for this reason.
    OverMonthlyRequests,
    /// More minutes in the month than the policy allows for this reason.
    OverMonthlyMinutes,
}

/// What is left of each limit of the reason before this request; null = that limit is not set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExcuseRemaining {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_requests: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_minutes: Option<i64>,
    /// Of the work day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub daily_minutes: Option<i64>,
}

/// What is left of the limits of one reason, never below zero.
pub fn excuse_remaining(limits: Option<ExcuseReasonLimits>, used: ExcuseUsage) -> ExcuseRemaining {
    let limits = limits.unwrap_or_default();
    let left = |limit: Option<i64>, used: i64| limit.map(|limit| (limit - used).max(0));
    ExcuseRemaining {
        monthly_requests: left(limits.monthly_requests, used.month_requests),
        monthly_minutes: left(limits.monthly_minutes, used.month_minutes),
        daily_minutes: left(limits.daily_minutes, used.day_minutes),
    }
}

/// The first reason the rules refuse the request, in the order a person fixes them: the kind, the reason, how
/// far back, then the day, the month's count and the month's minutes. A limit itself is allowed. `used` is of
/// the SAME reason: personal and work requests never count against each other.
pub fn excuse_verdict(
    rules: &ExcuseRules,
    ask: ExcuseAsk,
    used: ExcuseUsage,
) -> Option<ExcusePolicyProblem> {
    if !rules.kinds.contains(&ask.kind) {
        return Some(ExcusePolicyProblem::KindNotAllowed);
    }
    let allowed = match ask.reason {
        ExcuseReasonKind::Personal => rules.reasons.personal(),
        ExcuseReasonKind::Work => rules.reasons.work(),
    };
    if !allowed {
        return Some(ExcusePolicyProblem::ReasonNotAllowed);
    }
    let limits = rules.limits_of(ask.reason)?;
    let over = |limit: Option<i64>, with_this: i64| limit.is_some_and(|limit| with_this > limit);
    if over(limits.past_days, ask.days_back) {
        Some(ExcusePolicyProblem::TooFarBack)
    } else if over(limits.daily_minutes, used.day_minutes + ask.minutes) {
        Some(ExcusePolicyProblem::OverDailyMinutes)
    } else if over(limits.monthly_requests, used.month_requests + 1) {
        Some(ExcusePolicyProblem::OverMonthlyRequests)
    } else if over(limits.monthly_minutes, used.month_minutes + ask.minutes) {
        Some(ExcusePolicyProblem::OverMonthlyMinutes)
    } else {
        None
    }
}

/// The punch-correction policy of one employee.
pub(crate) async fn punch_correction_for(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    on: NaiveDate,
) -> Result<Resolved<PunchCorrectionRules>, AppError> {
    let units = chains(tx, std::slice::from_ref(employee)).await?;
    let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let policies =
        load_kind_for(tx, TimePolicyKind::PunchCorrection, Some(employee.id), on).await?;
    resolve(
        &policies,
        employee.id,
        chain,
        PunchCorrectionRules::default(),
    )
}

/// The part of the hourly basic wage paid on top of the hourly wage for overtime, per employee, from the
/// overtime policy that covers him (payroll, T-0237). Without a policy: the legal 50 %. `on` = the last day of
/// the pay month: a group a policy names is judged at that date ([`fill_group_members`]), so a month calculated
/// again later does not follow a group rule that only holds since. The policies, their order and the org units
/// are the ones of now, as before.
pub async fn overtime_premiums(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    on: NaiveDate,
) -> Result<HashMap<Uuid, i32>, AppError> {
    let policies = load_kind(tx, TimePolicyKind::Overtime, on).await?;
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
            group_ids: Vec::new(),
            group_members: HashSet::new(),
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
    fn the_whole_lateness_counts_from_its_day_and_past_days_keep_what_they_had() {
        let day = |month: u32, day: u32| NaiveDate::from_ymd_opt(2027, month, day).unwrap();
        let civil = |month: u32, d: u32| CivilDate::from_naive(day(month, d));
        let off = ExcuseRules::builtin();
        let on = ExcuseRules {
            whole_lateness_over_grace: true,
            ..ExcuseRules::builtin()
        };
        // Switched on: from today, and no day of the past changes.
        let (stored, changed) = on.dated(Some(&off), day(3, 10)).unwrap();
        assert_eq!(
            (stored.whole_lateness_from, changed),
            (Some(civil(3, 10)), None)
        );
        assert!(!stored.whole_lateness_on(day(3, 9)) && stored.whole_lateness_on(day(3, 10)));
        // Saved again without a day: the day it has.
        let (again, changed) = on.dated(Some(&stored), day(4, 1)).unwrap();
        assert_eq!((again.clone(), changed), (stored.clone(), None));
        // Asked from an earlier day: those days change, and only those.
        let earlier = ExcuseRules {
            whole_lateness_from: Some(civil(3, 1)),
            ..on.clone()
        };
        let (moved, changed) = earlier.dated(Some(&again), day(4, 1)).unwrap();
        assert_eq!(moved.whole_lateness_from, Some(civil(3, 1)));
        assert_eq!(changed, Some((day(3, 1), day(3, 9))));
        // Switched off: from today on each shift's own rule, the days it counted stay counted.
        let (ended, changed) = off.dated(Some(&moved), day(4, 5)).unwrap();
        assert_eq!((ended.whole_lateness_from, changed), (None, None));
        assert!(ended.whole_lateness_on(day(3, 1)) && ended.whole_lateness_on(day(4, 4)));
        assert!(!ended.whole_lateness_on(day(4, 5)) && !ended.whole_lateness_on(day(2, 28)));
        // On again: the gap stays a gap. What a client sends as history is not read.
        let sent = ExcuseRules {
            whole_lateness_before: Vec::new(),
            ..on.clone()
        };
        let (back, _) = sent.dated(Some(&ended), day(5, 1)).unwrap();
        assert!(back.whole_lateness_on(day(4, 4)) && !back.whole_lateness_on(day(4, 20)));
        assert!(back.whole_lateness_on(day(5, 1)));
        // Switched on and off on one day leaves nothing behind.
        let (none, _) = off.dated(Some(&stored), day(3, 10)).unwrap();
        assert_eq!(none, off);
        // Ticked before it had an effect: no day, so nothing is counted.
        assert!(!on.whole_lateness_on(day(3, 10)));
        let far = ExcuseRules {
            whole_lateness_from: Some(CivilDate::from_naive(
                NaiveDate::from_ymd_opt(2030, 1, 1).unwrap(),
            )),
            ..on
        };
        assert!(far.dated(None, day(3, 10)).is_err());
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

    #[test]
    fn an_employee_named_by_two_policies_is_a_conflict_and_the_higher_one_wins() {
        let (in_group, in_both, alone) =
            (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let (team, group) = (Uuid::from_u128(50), Uuid::from_u128(60));
        let mut by_group = row(1, false, &[], &[]);
        by_group.group_ids = vec![group];
        by_group.group_members = HashSet::from([in_group, in_both]);
        let by_unit = row(2, false, &[team], &[]);
        let everybody = row(3, true, &[], &[]);
        let chain: &[Uuid] = &[team];
        let no_unit: &[Uuid] = &[];
        let people = vec![(alone, no_unit), (in_both, chain), (in_group, no_unit)];
        // A member of the group gets the group's policy.
        assert_eq!(
            winner(&[by_group.clone(), everybody.clone()], in_group, &[]).map(|p| p.position),
            Some(1)
        );
        assert_eq!(
            winner(&[by_group.clone(), everybody.clone()], alone, &[]).map(|p| p.position),
            Some(3)
        );
        // In the group and in the unit: the higher policy wins, and he is reported with the winner named. The
        // policy for everybody below is the fallback of the others, not a conflict.
        let list = [by_group.clone(), by_unit.clone(), everybody.clone()];
        assert_eq!(
            conflicts(&list, &people),
            vec![TimePolicyConflict {
                employee_id: in_both,
                winner_policy_id: by_group.id,
                other_policy_ids: vec![by_unit.id],
            }]
        );
        // The other order: the unit's policy wins for him.
        let list = [by_unit.clone(), by_group.clone(), everybody.clone()];
        assert_eq!(conflicts(&list, &people)[0].winner_policy_id, by_unit.id);
        // A policy for everybody ABOVE the named ones: they never apply, and HR is told for each person.
        let list = [everybody.clone(), by_group.clone(), by_unit.clone()];
        let found = conflicts(&list, &people);
        assert_eq!(
            found.iter().map(|c| c.employee_id).collect::<Vec<_>>(),
            vec![in_group, in_both]
        );
        assert!(found.iter().all(|c| c.winner_policy_id == everybody.id));
        assert_eq!(found[1].other_policy_ids, vec![by_group.id, by_unit.id]);
        // One policy each: nothing to report.
        assert!(conflicts(&[by_group, everybody], &people).is_empty());
    }

    fn ask(kind: ExcuseKind, reason: ExcuseReasonKind, minutes: i64) -> ExcuseAsk {
        ExcuseAsk {
            kind,
            reason,
            minutes,
            days_back: 0,
        }
    }

    #[test]
    fn the_excuse_policy_limits_each_reason_alone() {
        let personal = ExcuseReasonLimits {
            monthly_requests: Some(2),
            monthly_minutes: Some(180),
            daily_minutes: Some(120),
            past_days: Some(3),
        };
        let rules = ExcuseRules {
            kinds: vec![ExcuseKind::LateArrival, ExcuseKind::MidDay],
            reasons: ExcuseReasons::PersonalAndWork,
            personal: Some(personal),
            work: None,
            ..ExcuseRules::builtin()
        };
        let late = |minutes| ask(ExcuseKind::LateArrival, ExcuseReasonKind::Personal, minutes);
        let none = ExcuseUsage::default();
        assert_eq!(
            excuse_verdict(&rules, late(120), none),
            None,
            "the limit itself is allowed"
        );
        assert_eq!(
            excuse_verdict(&rules, late(121), none),
            Some(ExcusePolicyProblem::OverDailyMinutes)
        );
        assert_eq!(
            excuse_verdict(
                &rules,
                ask(ExcuseKind::EarlyLeave, ExcuseReasonKind::Personal, 30),
                none
            ),
            Some(ExcusePolicyProblem::KindNotAllowed)
        );
        // Two personal requests of 60 minutes this month: a third is one too many, whatever its length.
        let used = ExcuseUsage {
            month_requests: 2,
            month_minutes: 120,
            day_minutes: 0,
        };
        assert_eq!(
            excuse_verdict(&rules, late(10), used),
            Some(ExcusePolicyProblem::OverMonthlyRequests)
        );
        assert_eq!(
            excuse_remaining(rules.personal, used),
            ExcuseRemaining {
                monthly_requests: Some(0),
                monthly_minutes: Some(60),
                daily_minutes: Some(120),
            }
        );
        // One request of 150 minutes on other days: 31 more are over the month's minutes, 30 are not.
        let used = ExcuseUsage {
            month_requests: 1,
            month_minutes: 150,
            day_minutes: 0,
        };
        assert_eq!(
            excuse_verdict(&rules, late(31), used),
            Some(ExcusePolicyProblem::OverMonthlyMinutes)
        );
        assert_eq!(excuse_verdict(&rules, late(30), used), None);
        // Work reasons have no limit here: what was used for personal reasons is not theirs, and the caller
        // counts each reason alone.
        let work = ask(ExcuseKind::MidDay, ExcuseReasonKind::Work, 600);
        assert_eq!(excuse_verdict(&rules, work, none), None);
        assert_eq!(
            excuse_remaining(rules.work, none),
            ExcuseRemaining::default()
        );
        // Four days back, three allowed.
        let old = ExcuseAsk {
            days_back: 4,
            ..late(10)
        };
        assert_eq!(
            excuse_verdict(&rules, old, none),
            Some(ExcusePolicyProblem::TooFarBack)
        );
        // A policy for work reasons only refuses a personal one.
        let work_only = ExcuseRules {
            reasons: ExcuseReasons::WorkOnly,
            personal: None,
            ..rules
        };
        assert_eq!(
            excuse_verdict(&work_only, late(10), none),
            Some(ExcusePolicyProblem::ReasonNotAllowed)
        );
        // Before policies: everything is allowed.
        assert_eq!(
            excuse_verdict(&ExcuseRules::builtin(), late(1_000), used),
            None
        );
        for kind in ExcuseKind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.db_value());
            assert_eq!(ExcuseKind::from_db(kind.db_value()), Some(kind));
        }
        for reason in [ExcuseReasonKind::Personal, ExcuseReasonKind::Work] {
            assert_eq!(serde_json::to_value(reason).unwrap(), reason.db_value());
            assert_eq!(ExcuseReasonKind::from_db(reason.db_value()), Some(reason));
        }
    }
}
