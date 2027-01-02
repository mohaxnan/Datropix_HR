//! The attendance differences that a final settlement takes (T-0290). Somebody who left is in no later run, so a changed day of a closed
//! month has nobody else to pay or take it.
//!
//! - **Which**: his open differences that no payslip holds, once no later run covers him ([`corrections::waits_for`]). Before that the
//!   next run takes them.
//! - **How much**: the arithmetic of a run ([`attendance_difference::priced`]). The days of one month are priced one after another, so they
//!   add up to the one line of a run: first those HR had added to a salary, then those nobody decided, for these are measured against all that
//!   was settled (a run never has both). Settled is what was taken: a day that HR had added to a salary and that this settlement leaves out or
//!   does not take back counts as nothing, here and for whatever becomes known later (q1142-8). What its month paid as overtime by hand is said
//!   beside it and is in no sum.
//! - **Both directions.** Against him without a consent and without the limit of half a wage, as the loans and the custody of the same
//!   settlement. Not when the company does not take back differences: HR cannot override that.
//! - **Once**: `payroll_settlement_differences` keeps what HR chose, and from the sending on the claim. Claimed means: no run takes it, nobody
//!   decides it on its sheet, and its sheet is not reopened. [`hold`] is taken before it: the sheets of his legal entities, then their runs
//!   that are not locked. A run that was locked since has the difference in a payslip, and it is no line any more.
//! - **The decision** stays in `time_sheet_differences` and is written at the confirmation ([`settle`]).
//!
//! No permission check: `eos` makes its own. A reason is free text: never logged, never in the audit log.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use attendance::sheet::{OpenDifference, SettledDifference, SheetDifferenceCause};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use serde::{Deserialize, Serialize};
use tenancy::settings::SheetDifferenceRecovery;
use uuid::Uuid;

use crate::attendance_difference::Asked;
use crate::corrections::{self, PayslipCorrectionWaitsFor};
use crate::open_differences::month_text;
use crate::{attendance_difference, conflict, invalid, query_failed, time_locks};

const MIN_REASON: usize = 10;
const MAX_REASON: usize = 300;

/// What the sheet says of a difference that a settlement took; the employee may see it there.
const TAKEN_REASON: &str = "المخالصة النهائية / Final settlement";

/// What becomes of a difference in the settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementDifferenceState {
    /// It is in the net.
    Taken,
    /// HR left it out with a reason. A later change of the day is measured as if nothing had been paid or taken for it, also when it was
    /// settled by hand.
    LeftOut,
    /// Overtime of the day waits for an answer (`accepted_minutes`).
    OvertimeOpen,
    /// The day changed after the choice; choose again. Blocks sending.
    Changed,
    /// Its month was not paid from its sheet, or a formula cannot be worked out: settle it with an addition or a deduction and leave it out.
    NotPriced,
    /// It is against him and the company does not take back attendance differences.
    NotTakenBack,
    /// Its sheet waits for its review.
    InReview,
}

impl SettlementDifferenceState {
    /// The settlement has an answer for it: nobody else has to settle it.
    pub const fn is_settled(self) -> bool {
        matches!(
            self,
            SettlementDifferenceState::Taken | SettlementDifferenceState::LeftOut
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementDifferenceChoice {
    Take,
    LeaveOut,
}

impl SettlementDifferenceChoice {
    pub const fn db_value(self) -> &'static str {
        match self {
            SettlementDifferenceChoice::Take => "TAKE",
            SettlementDifferenceChoice::LeaveOut => "LEAVE_OUT",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "TAKE" => Some(SettlementDifferenceChoice::Take),
            "LEAVE_OUT" => Some(SettlementDifferenceChoice::LeaveOut),
            _ => None,
        }
    }
}

/// The choice about one attendance difference in a settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementDifferenceChosen {
    pub choice: SettlementDifferenceChoice,
    /// Overtime that was accepted with TAKE; null when none waited.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accepted_minutes: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub chosen_by: Option<EmployeeRef>,
    pub chosen_at: Timestamp,
}

/// A changed attendance day of a closed month in a settlement. The settlement keeps it as calculated, without `choice`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementDifferenceLine {
    /// `/v1/time/sheet-differences/{id}`.
    pub difference_id: Uuid,
    /// `YYYY-MM`: the month whose attendance sheet has the day.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub work_date: CivilDate,
    pub cause: SheetDifferenceCause,
    pub state: SettlementDifferenceState,
    /// What it is worth, as a payroll run would pay it; below zero = taken from him. The days of one month are priced one after another, so
    /// they add up to the one line of a run; one that is not taken says what it would add, and a later change of its day is measured as if it
    /// had not been. Null while it cannot be priced or its overtime is not answered.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// The part for overtime when its month paid overtime by hand: in neither `amount` nor the net, for HR to settle by hand. Null when there
    /// is none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by_hand: Option<Money>,
    /// Overtime of the day that nobody accepted or refused on its sheet; 0 = none.
    pub overtime_waiting_minutes: i64,
    /// How many of them to offer: fewer than waiting when an approved request asked for fewer.
    pub overtime_offered_minutes: i64,
    /// The day as it is now; sent back with the choice.
    pub facts_key: String,
    /// What somebody chose about it in this settlement; null when nobody did.
    // Not `skip_deserializing`: that also takes the field out of the schema.
    #[serde(default, deserialize_with = "never_kept")]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub choice: Option<SettlementDifferenceChosen>,
}

/// A settlement keeps its lines without the choice: it stands in its own table.
fn never_kept<'de, D: serde::Deserializer<'de>>(
    kept: D,
) -> Result<Option<SettlementDifferenceChosen>, D::Error> {
    serde::de::IgnoredAny::deserialize(kept).map(|_| None)
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementDifferenceInput {
    pub choice: SettlementDifferenceChoice,
    /// 10–300 characters after trimming. Required with LEAVE_OUT, and with TAKE when other overtime is accepted than offered.
    #[serde(default)]
    pub reason: Option<String>,
    /// With TAKE, required when `overtime_waiting_minutes` is above 0 (0 to those minutes); not allowed otherwise.
    #[serde(default)]
    pub accepted_minutes: Option<i64>,
    /// The `facts_key` of the line. The day is another one by now: 409 `facts_key` DAY_CHANGED.
    pub facts_key: String,
}

/// (to pay, to take) of the lines that are taken, both 0 or above.
pub fn sums(lines: &[SettlementDifferenceLine]) -> (i64, i64) {
    let taken = lines
        .iter()
        .filter(|line| line.state == SettlementDifferenceState::Taken);
    taken
        .filter_map(|line| line.amount)
        .fold((0, 0), |(pay, take), amount| {
            let amount = amount.halalas();
            (pay + amount.max(0), take - amount.min(0))
        })
}

/// Do the answers of `now` say something else than those of `then`: another day taken or left out, or another amount for one? What is open
/// does not count.
pub fn moved(then: &[SettlementDifferenceLine], now: &[SettlementDifferenceLine]) -> bool {
    let answers = |lines: &[SettlementDifferenceLine]| {
        let settled = lines.iter().filter(|line| line.state.is_settled());
        settled
            .map(|line| {
                let taken = line.state == SettlementDifferenceState::Taken;
                let amounts = [line.amount, line.by_hand].map(|one| one.map(Money::halalas));
                (line.difference_id, (taken, amounts))
            })
            .collect::<BTreeMap<_, _>>()
    };
    answers(then) != answers(now)
}

/// The first line of `now` that takes money from him and is new, or takes more than in `then`: whoever sends it has not seen it.
pub fn taken_unseen<'a>(
    then: &[SettlementDifferenceLine],
    now: &'a [SettlementDifferenceLine],
) -> Option<&'a SettlementDifferenceLine> {
    let taken = |line: &SettlementDifferenceLine| {
        let amount = line.amount.map_or(0, Money::halalas);
        if line.state == SettlementDifferenceState::Taken {
            amount.min(0).saturating_neg()
        } else {
            0
        }
    };
    let seen: HashMap<Uuid, i64> = then
        .iter()
        .map(|line| (line.difference_id, taken(line)))
        .collect();
    now.iter()
        .find(|line| taken(line) > seen.get(&line.difference_id).copied().unwrap_or(0))
}

// --- what stands ----------------------------------------------------------------------------------

/// A standing row of `payroll_settlement_differences`.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Stored {
    settlement_id: Uuid,
    difference_id: Uuid,
    choice: String,
    accepted_minutes: Option<i32>,
    reason: Option<String>,
    facts_digest: String,
    chosen_by_membership_id: Uuid,
    chosen_at: DateTime<Utc>,
    claimed: bool,
}

impl Stored {
    fn choice(&self) -> Result<SettlementDifferenceChoice, AppError> {
        SettlementDifferenceChoice::from_db(&self.choice).ok_or_else(AppError::internal)
    }
}

async fn standing(tx: &mut TenantTx, settlements: &[Uuid]) -> Result<Vec<Stored>, AppError> {
    if settlements.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_as(
        "SELECT settlement_id, difference_id, choice, accepted_minutes, reason, facts_digest, chosen_by_membership_id, chosen_at, \
                claimed_at IS NOT NULL AS claimed \
         FROM payroll_settlement_differences WHERE tenant_id = $1 AND settlement_id = ANY($2) AND ended_at IS NULL \
         ORDER BY chosen_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlements)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what a settlement does with differences"))
}

/// Those of `differences` that a settlement has which was sent or confirmed.
pub(crate) async fn claimed_among(
    tx: &mut TenantTx,
    differences: &[Uuid],
) -> Result<Vec<Uuid>, AppError> {
    if differences.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        "SELECT difference_id FROM payroll_settlement_differences \
         WHERE tenant_id = $1 AND difference_id = ANY($2) AND ended_at IS NULL AND claimed_at IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(differences)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which differences settlements have"))
}

/// The differences of `employees` that a settlement has which was sent or confirmed.
pub(crate) async fn claimed_of(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let claimed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT difference_id FROM payroll_settlement_differences \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND claimed_at IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed(
        "read which differences of people settlements have",
    ))?;
    Ok(claimed.into_iter().collect())
}

/// The differences of `employee` that a sent or confirmed settlement left out: nobody paid or took them.
pub(crate) async fn left_out_of(tx: &mut TenantTx, employee: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT difference_id FROM payroll_settlement_differences \
         WHERE tenant_id = $1 AND employee_id = $2 AND claimed_at IS NOT NULL AND choice = 'LEAVE_OUT'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which differences a settlement left out"))
}

/// Fills `choice` of the lines of each of `settlements` (id, lines).
pub async fn fill_choices(
    tx: &mut TenantTx,
    settlements: &mut [(Uuid, &mut Vec<SettlementDifferenceLine>)],
) -> Result<(), AppError> {
    let with_lines = settlements.iter().filter(|(_, lines)| !lines.is_empty());
    let ids: Vec<Uuid> = with_lines.map(|(id, _)| *id).collect();
    let rows = standing(tx, &ids).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let who: Vec<Uuid> = rows.iter().map(|row| row.chosen_by_membership_id).collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &who).await?;
    for (settlement, lines) in settlements {
        for line in lines.iter_mut() {
            let wanted = (*settlement, line.difference_id);
            let row = rows
                .iter()
                .find(|row| (row.settlement_id, row.difference_id) == wanted);
            line.choice = match row {
                Some(row) => Some(SettlementDifferenceChosen {
                    choice: row.choice()?,
                    accepted_minutes: row.accepted_minutes.map(i64::from),
                    reason: row.reason.clone(),
                    chosen_by: people.get(&row.chosen_by_membership_id).cloned(),
                    chosen_at: Timestamp::from_datetime(row.chosen_at),
                }),
                None => None,
            };
        }
    }
    Ok(())
}

// --- the lines ------------------------------------------------------------------------------------

/// One difference with what was chosen about it.
struct Day {
    open: OpenDifference,
    /// Of the day as it is now.
    digest: String,
    chosen: Option<(SettlementDifferenceChoice, Stored)>,
}

impl Day {
    /// Overtime nobody answered. An added one was answered on its sheet.
    fn waiting(&self) -> i64 {
        if self.open.added_at.is_some() {
            0
        } else {
            self.open.after.overtime_waiting_minutes
        }
    }

    fn offered(&self) -> i64 {
        if self.waiting() == 0 {
            0
        } else {
            self.open.after.offered_minutes()
        }
    }

    /// The day changed since somebody left it out or answered its overtime. Plainly taken, it is taken as it is.
    fn outdated(&self) -> bool {
        self.chosen.as_ref().is_some_and(|(choice, row)| {
            row.facts_digest != self.digest
                && (*choice == SettlementDifferenceChoice::LeaveOut || self.waiting() > 0)
        })
    }

    fn left_out(&self) -> bool {
        let left_out = |(choice, _): &(SettlementDifferenceChoice, Stored)| {
            *choice == SettlementDifferenceChoice::LeaveOut
        };
        !self.outdated() && self.chosen.as_ref().is_some_and(left_out)
    }

    /// The overtime that was accepted of what waits.
    fn accepted(&self) -> Option<i64> {
        if self.waiting() == 0 || self.outdated() {
            return None;
        }
        let (_, row) = self.chosen.as_ref()?;
        row.accepted_minutes.map(i64::from)
    }

    /// Before its price is asked for: None = ask.
    fn state_without_price(&self) -> Option<SettlementDifferenceState> {
        if self.open.in_review {
            return Some(SettlementDifferenceState::InReview);
        }
        // Without an answer on the overtime it has no amount.
        if self.waiting() == 0 || self.accepted().is_some() {
            return None;
        }
        Some(if self.outdated() {
            SettlementDifferenceState::Changed
        } else if self.left_out() {
            SettlementDifferenceState::LeftOut
        } else {
            SettlementDifferenceState::OvertimeOpen
        })
    }

    /// With what it adds to those before it (amount, by hand), or None: it cannot be priced.
    fn state(&self, worth: Option<(i64, i64)>, take_back: bool) -> SettlementDifferenceState {
        if !take_back && worth.is_some_and(against) {
            SettlementDifferenceState::NotTakenBack
        } else if self.outdated() {
            SettlementDifferenceState::Changed
        } else if self.left_out() {
            SettlementDifferenceState::LeftOut
        } else if worth.is_none() {
            SettlementDifferenceState::NotPriced
        } else {
            SettlementDifferenceState::Taken
        }
    }
}

/// Is (amount, by hand) against him? With something in `amount` for him it is paid, and the part by hand is a warning.
fn against((amount, by_hand): (i64, i64)) -> bool {
    amount < 0 || (amount == 0 && by_hand < 0)
}

/// sha256 of each of `texts`, as the table keeps it.
async fn digests(tx: &mut TenantTx, texts: &[String]) -> Result<Vec<String>, AppError> {
    sqlx::query_scalar(
        "SELECT encode(sha256(convert_to(one.text, 'UTF8')), 'hex') \
         FROM unnest($1::text[]) WITH ORDINALITY AS one(text, place) ORDER BY one.place",
    )
    .bind(texts)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("digest the days of differences"))
}

/// What `settlement` of `employee` can settle, with what stands there.
async fn days_of(
    tx: &mut TenantTx,
    employee: Uuid,
    settlement: Option<Uuid>,
) -> Result<Vec<Day>, AppError> {
    let mut open = attendance::sheet::open_of_person(tx, employee).await?;
    if open.is_empty() {
        return Ok(Vec::new());
    }
    let holders = attendance_difference::holders(tx, &[employee]).await?;
    open.retain(|day| !holders.contains_key(&day.id));
    let rows = match settlement {
        Some(settlement) => standing(tx, &[settlement]).await?,
        None => Vec::new(),
    };
    // What the settlement has already stays with it, also when his last run was sent back meanwhile.
    let has_some = rows.iter().any(|row| row.claimed);
    if open.is_empty() || !(has_some || left_for_good(tx, employee).await?) {
        return Ok(Vec::new());
    }
    let mut rows: HashMap<Uuid, Stored> = rows
        .into_iter()
        .map(|row| (row.difference_id, row))
        .collect();
    let keys: Vec<String> = open.iter().map(|day| day.after.key()).collect();
    let digests = digests(tx, &keys).await?;
    open.into_iter()
        .zip(digests)
        .map(|(open, digest)| {
            let chosen = match rows.remove(&open.id) {
                Some(row) => Some((row.choice()?, row)),
                None => None,
            };
            Ok(Day {
                open,
                digest,
                chosen,
            })
        })
        .collect()
}

/// No later run covers him.
async fn left_for_good(tx: &mut TenantTx, employee: Uuid) -> Result<bool, AppError> {
    let waits = corrections::waits_for(tx, &[employee]).await?;
    Ok(waits.get(&employee) == Some(&PayslipCorrectionWaitsFor::FinalSettlement))
}

/// What `settlement` (None while it is made) does with each difference of `employee`, the oldest day first, without `choice`. Empty while a
/// later run covers him.
pub async fn lines(
    tx: &mut TenantTx,
    employee: Uuid,
    settlement: Option<Uuid>,
) -> Result<Vec<SettlementDifferenceLine>, AppError> {
    let days = days_of(tx, employee, settlement).await?;
    price(tx, employee, &days).await
}

async fn price(
    tx: &mut TenantTx,
    employee: Uuid,
    days: &[Day],
) -> Result<Vec<SettlementDifferenceLine>, AppError> {
    if days.is_empty() {
        return Ok(Vec::new());
    }
    let pricing = Pricing {
        employee,
        unpaid_types: leave::payroll::unpaid_type_codes(tx).await?,
        accepted: days
            .iter()
            .filter_map(|day| Some((day.open.id, day.accepted()?)))
            .collect(),
    };
    let recovery = tenancy::settings::sheet_policy(tx)
        .await?
        .difference_recovery;
    let take_back = recovery != SheetDifferenceRecovery::Off;
    let mut lines = Vec::with_capacity(days.len());
    let mut months: BTreeMap<(NaiveDate, Uuid, bool), Vec<usize>> = BTreeMap::new();
    for (place, day) in days.iter().enumerate() {
        let open = &day.open;
        let state = day.state_without_price();
        if state.is_none() {
            let undecided = open.added_at.is_none();
            let month = (open.month, open.version, undecided);
            months.entry(month).or_default().push(place);
        }
        lines.push(SettlementDifferenceLine {
            difference_id: open.id,
            month: month_text(open.month),
            work_date: CivilDate::from_naive(open.date),
            cause: open.cause,
            state: state.unwrap_or(SettlementDifferenceState::NotPriced),
            amount: None,
            by_hand: None,
            overtime_waiting_minutes: day.waiting(),
            overtime_offered_minutes: day.offered(),
            facts_key: open.after.key_without_leave(),
            choice: None,
        });
    }
    // Added to a salary and not taken here, at least not yet: nothing is measured against them (q1142-8).
    let added = days.iter().filter(|day| day.open.added_at.is_some());
    let mut aside: BTreeSet<Uuid> = added.map(|day| day.open.id).collect();
    // By month and in the order a run reads them: what each adds to those before it that are taken. Never an added one together with one
    // nobody decided: what was settled between the two would be in neither price (q1142-1). The added ones first, for the others are
    // measured against those of them that are taken.
    for ((month, version, _), mut places) in months {
        let month = (month, version);
        places.sort_by_key(|place| {
            let open = &days[*place].open;
            (open.added_at, open.created_at, open.id)
        });
        let mut taken = Vec::with_capacity(places.len());
        let mut before = (0, 0);
        for place in places {
            let day = &days[place];
            taken.push(day.open.id);
            let now = pricing.of(tx, month, &taken, &aside).await?;
            let adds = now.map(|now| (now.0 - before.0, now.1 - before.1));
            lines[place].state = day.state(adds, take_back);
            lines[place].set(adds);
            match now {
                Some(now) if lines[place].state == SettlementDifferenceState::Taken => {
                    aside.remove(&day.open.id);
                    before = now;
                }
                _ => {
                    taken.pop();
                }
            }
        }
    }
    Ok(lines)
}

/// What every price of one settlement is worked out with.
struct Pricing {
    employee: Uuid,
    unpaid_types: HashSet<String>,
    accepted: HashMap<Uuid, i64>,
}

impl Pricing {
    /// (amount, by hand) of `differences` of one month and version together. `aside` as in [`Asked`].
    async fn of(
        &self,
        tx: &mut TenantTx,
        (month, version): (NaiveDate, Uuid),
        differences: &[Uuid],
        aside: &BTreeSet<Uuid>,
    ) -> Result<Option<(i64, i64)>, AppError> {
        let aside: Vec<Uuid> = aside.iter().copied().collect();
        let asked = Asked {
            differences,
            accepted: &self.accepted,
            aside: &aside,
        };
        let (employee, unpaid) = (self.employee, &self.unpaid_types);
        let priced =
            attendance_difference::priced(tx, employee, month, version, asked, unpaid).await?;
        Ok(priced.map(|priced| (priced.amount(), priced.by_hand())))
    }
}

impl SettlementDifferenceLine {
    fn set(&mut self, worth: Option<(i64, i64)>) {
        self.amount = worth.map(|(amount, _)| Money::from_halalas(amount));
        self.by_hand = worth
            .filter(|(_, by_hand)| *by_hand != 0)
            .map(|(_, by_hand)| Money::from_halalas(by_hand));
    }
}

// --- choosing -------------------------------------------------------------------------------------

/// The fields of a choice about a difference with `waiting` minutes of overtime, of which `offered` were offered.
fn check(
    input: &SettlementDifferenceInput,
    waiting: i64,
    offered: i64,
) -> Result<(Option<i64>, Option<String>), AppError> {
    let reason = input.reason.as_deref().map(str::trim);
    let reason = reason.filter(|reason| !reason.is_empty());
    if reason.is_some_and(|reason| !(MIN_REASON..=MAX_REASON).contains(&reason.chars().count())) {
        return Err(invalid("reason", "LENGTH"));
    }
    let answers = input.choice == SettlementDifferenceChoice::Take && waiting > 0;
    let accepted = match input.accepted_minutes {
        None if answers => return Err(invalid("accepted_minutes", "REQUIRED")),
        Some(_) if !answers => return Err(invalid("accepted_minutes", "NOT_ALLOWED")),
        Some(minutes) if !(0..=waiting).contains(&minutes) => {
            return Err(invalid("accepted_minutes", "INVALID_VALUE"));
        }
        accepted => accepted,
    };
    let other = accepted.is_some_and(|minutes| minutes != offered);
    if reason.is_none() && (other || input.choice == SettlementDifferenceChoice::LeaveOut) {
        return Err(invalid("reason", "REQUIRED"));
    }
    Ok((accepted, reason.map(str::to_owned)))
}

/// Stores what `by` chooses about `difference` in the DRAFT `settlement` of `employee`, whose row the caller has locked. False: the same
/// stands already. 404 when it is no difference of his; 409 and 400 as the contract of `chooseEosSettlementDifference` says.
pub async fn choose(
    tx: &mut TenantTx,
    by: Uuid,
    (settlement, employee): (Uuid, Uuid),
    difference: Uuid,
    input: &SettlementDifferenceInput,
) -> Result<bool, AppError> {
    let days = days_of(tx, employee, Some(settlement)).await?;
    let Some(day) = days.iter().find(|day| day.open.id == difference) else {
        if !attendance::sheet::is_difference_of(tx, difference, employee).await? {
            return Err(AppError::not_found());
        }
        return Err(conflict(
            "This attendance difference is not for the settlement: a payroll run has it or will take it, or it is settled by now.",
            "difference_id",
            "NOT_HERE",
        ));
    };
    if day.open.in_review {
        return Err(conflict(
            "The attendance sheet of this day waits for its review. Settle the difference after the sheet is approved.",
            "difference_id",
            "IN_REVIEW",
        ));
    }
    if !day.open.after.key_matches(&input.facts_key) {
        return Err(conflict(
            "This day changed. Read the settlement again before you choose.",
            "facts_key",
            "DAY_CHANGED",
        ));
    }
    // With overtime to answer, the answer decides the direction.
    if day.waiting() == 0 {
        let lines = price(tx, employee, &days).await?;
        let mut of_it = lines.iter().filter(|line| line.difference_id == difference);
        if of_it.any(|line| line.state == SettlementDifferenceState::NotTakenBack) {
            return Err(conflict(
                "Your company does not take back attendance differences, so the settlement never has this one.",
                "difference_id",
                "NOT_TAKEN_BACK",
            ));
        }
    }
    let (accepted, reason) = check(input, day.waiting(), day.offered())?;
    // Taken as it is, without an answer or a reason, is what happens without a choice.
    let plain =
        input.choice == SettlementDifferenceChoice::Take && accepted.is_none() && reason.is_none();
    let same = match &day.chosen {
        None => plain,
        Some((choice, row)) => {
            let stands = (*choice, row.accepted_minutes.map(i64::from), &row.reason);
            stands == (input.choice, accepted, &reason) && (plain || row.facts_digest == day.digest)
        }
    };
    if same {
        return Ok(false);
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE payroll_settlement_differences SET ended_at = clock_timestamp(), claimed_at = NULL \
         WHERE tenant_id = $1 AND settlement_id = $2 AND difference_id = $3 AND ended_at IS NULL",
    )
    .bind(tenant)
    .bind(settlement)
    .bind(difference)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("end a choice about a difference"))?;
    if !plain {
        let accepted = accepted.map(i32::try_from).transpose();
        sqlx::query(
            "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, \
                    accepted_minutes, reason, facts_digest, chosen_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(tenant)
        .bind(settlement)
        .bind(difference)
        .bind(employee)
        .bind(input.choice.db_value())
        .bind(accepted.map_err(|_| invalid("accepted_minutes", "INVALID_VALUE"))?)
        .bind(&reason)
        .bind(&day.digest)
        .bind(by)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("store a choice about a difference"))?;
    }
    Ok(true)
}

// --- sending and deciding -------------------------------------------------------------------------

/// Before the lines of a settlement of `employee` are read for good: keeps his differences as they are until the transaction ends. `runs`:
/// also every run of his legal entities that is not locked, so none takes one of them or is locked meanwhile; 409 `PAYROLL_BUSY` (field
/// `month`) while one is being processed. Always sheets first, then runs.
pub async fn hold(tx: &mut TenantTx, employee: Uuid, runs: bool) -> Result<(), AppError> {
    let mut held: BTreeSet<Uuid> = BTreeSet::new();
    let open = loop {
        let open = attendance::sheet::open_of_person(tx, employee).await?;
        let of_open: BTreeSet<Uuid> = open.iter().map(|day| day.entity).collect();
        let more: BTreeSet<Uuid> = of_open.difference(&held).copied().collect();
        if more.is_empty() {
            break open;
        }
        attendance::sheet::hold_sheets(tx, &more).await?;
        held.extend(more);
    };
    if runs {
        let mut from: BTreeMap<Uuid, NaiveDate> = BTreeMap::new();
        for day in &open {
            let first = from.entry(day.entity).or_insert(day.month);
            *first = (*first).min(day.month);
        }
        for (entity, from) in from {
            time_locks::hold_runs_from(tx, entity, from).await?;
        }
    }
    Ok(())
}

/// The DRAFT `settlement` of `employee` is being sent by `by`: it has every difference of `lines` that it takes or leaves out from now on. The
/// caller holds [`hold`] with the runs and read `lines` after it.
pub async fn claim(
    tx: &mut TenantTx,
    by: Uuid,
    (settlement, employee): (Uuid, Uuid),
    lines: &[SettlementDifferenceLine],
) -> Result<(), AppError> {
    let settled = lines.iter().filter(|line| line.state.is_settled());
    let wanted: Vec<Uuid> = settled.map(|line| line.difference_id).collect();
    if wanted.is_empty() {
        return Ok(());
    }
    // Nobody chose about these: whoever sends it takes them.
    let days = days_of(tx, employee, Some(settlement)).await?;
    let unchosen = days
        .iter()
        .filter(|day| day.chosen.is_none() && wanted.contains(&day.open.id));
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE payroll_settlement_differences SET claimed_at = clock_timestamp() \
         WHERE tenant_id = $1 AND settlement_id = $2 AND difference_id = ANY($3) AND ended_at IS NULL",
    )
    .bind(tenant)
    .bind(settlement)
    .bind(&wanted)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("claim the differences of a settlement"))?;
    for day in unchosen {
        sqlx::query(
            "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, \
                    chosen_by_membership_id, claimed_at) VALUES ($1, $2, $3, $4, 'TAKE', $5, $6, clock_timestamp())",
        )
        .bind(tenant)
        .bind(settlement)
        .bind(day.open.id)
        .bind(employee)
        .bind(&day.digest)
        .bind(by)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("claim a difference for a settlement"))?;
    }
    let claimed = claimed_among(tx, &wanted).await?;
    if claimed.len() == wanted.len() {
        Ok(())
    } else {
        Err(AppError::internal())
    }
}

/// `settlement` is a DRAFT again: runs and sheets may have its differences. What was chosen stays.
pub async fn release(tx: &mut TenantTx, settlement: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_settlement_differences SET claimed_at = NULL \
         WHERE tenant_id = $1 AND settlement_id = $2 AND ended_at IS NULL AND claimed_at IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(query_failed("give back the differences of a settlement"))
}

/// `settlement` of `employee` is confirmed: the final decision on each difference it has. The caller holds [`hold`] and compared the lines of
/// now with the sent ones ([`moved`]).
pub async fn settle(tx: &mut TenantTx, settlement: Uuid, employee: Uuid) -> Result<(), AppError> {
    let mut settled = Vec::new();
    for row in standing(tx, &[settlement]).await? {
        if !row.claimed {
            continue;
        }
        settled.push(SettledDifference {
            id: row.difference_id,
            taken: row.choice()? == SettlementDifferenceChoice::Take,
            accepted: row.accepted_minutes.map(i64::from),
            reason: row.reason.unwrap_or_else(|| TAKEN_REASON.to_owned()),
            by: row.chosen_by_membership_id,
        });
    }
    attendance::sheet::settle_in_settlement(tx, employee, settlement, &settled).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: u128, state: SettlementDifferenceState, amount: i64) -> SettlementDifferenceLine {
        SettlementDifferenceLine {
            difference_id: Uuid::from_u128(id),
            month: "2026-11".to_owned(),
            work_date: CivilDate::from_naive(NaiveDate::from_ymd_opt(2026, 11, 8).unwrap()),
            cause: SheetDifferenceCause::Punch,
            state,
            amount: Some(Money::from_halalas(amount)),
            by_hand: None,
            overtime_waiting_minutes: 0,
            overtime_offered_minutes: 0,
            facts_key: String::new(),
            choice: None,
        }
    }

    #[test]
    fn a_line_answers_the_choice_and_is_read_back_without_it() {
        let mut chosen = line(1, SettlementDifferenceState::LeftOut, -300);
        chosen.choice = Some(SettlementDifferenceChosen {
            choice: SettlementDifferenceChoice::LeaveOut,
            accepted_minutes: None,
            reason: Some("synthetic reason".to_owned()),
            chosen_by: None,
            chosen_at: Timestamp::from_datetime(DateTime::UNIX_EPOCH),
        });
        let mut sent = serde_json::to_value(&chosen).unwrap();
        assert_eq!(sent["choice"]["choice"], "LEAVE_OUT");
        chosen.choice = None;
        let read = |sent: &serde_json::Value| {
            serde_json::from_value::<SettlementDifferenceLine>(sent.clone()).unwrap()
        };
        assert_eq!(read(&sent), chosen);
        sent.as_object_mut().unwrap().remove("choice");
        assert_eq!(read(&sent), chosen);
    }

    #[test]
    fn only_what_is_taken_is_in_the_sums() {
        use SettlementDifferenceState::{LeftOut, NotTakenBack, Taken};
        let lines = [
            line(1, Taken, 20_000),
            line(2, Taken, -5_000),
            line(3, LeftOut, 7_000),
            line(4, NotTakenBack, -9_000),
            line(5, Taken, -1),
        ];
        assert_eq!(sums(&lines), (20_000, 5_001));
        assert_eq!(sums(&[]), (0, 0));
    }

    #[test]
    fn what_is_due_to_him_is_paid_beside_a_part_by_hand_against_him() {
        for (worth, expected) in [
            ((-1, 0), true),
            ((-1, 500), true),
            ((0, -1), true),
            ((700, -500), false),
            ((0, 0), false),
            ((0, 500), false),
        ] {
            assert_eq!(against(worth), expected, "{worth:?}");
        }
    }

    #[test]
    fn a_settlement_moved_when_an_answer_or_its_amount_did() {
        use SettlementDifferenceState::{LeftOut, NotPriced, OvertimeOpen, Taken};
        let then = [line(1, Taken, 500), line(2, LeftOut, -300)];
        let other_order = [line(2, LeftOut, -300), line(1, Taken, 500)];
        assert!(!moved(&then, &other_order));
        assert!(moved(&then, &[line(1, Taken, 501), line(2, LeftOut, -300)]));
        assert!(moved(&then, &[line(1, Taken, 500), line(2, Taken, -300)]));
        assert!(moved(&then, &then[..1]));
        let and = |one| [then[0].clone(), then[1].clone(), one];
        assert!(moved(&then, &and(line(3, Taken, 0))));
        // Nobody can say what these are worth; they are a warning, as at the sending.
        assert!(!moved(&then, &and(line(3, OvertimeOpen, 0))));
        assert!(!moved(&then, &and(line(3, NotPriced, 0))));
    }

    #[test]
    fn what_takes_more_than_was_seen_is_named() {
        use SettlementDifferenceState::{LeftOut, Taken};
        let then = [
            line(1, Taken, -500),
            line(2, LeftOut, -300),
            line(3, Taken, 900),
        ];
        let unseen = |now: &[SettlementDifferenceLine]| {
            taken_unseen(&then, now).map(|line| line.difference_id.as_u128())
        };
        assert_eq!(unseen(&then), None);
        assert_eq!(unseen(&[line(1, Taken, -400), line(4, Taken, 50)]), None);
        assert_eq!(unseen(&[line(1, Taken, -501)]), Some(1));
        assert_eq!(unseen(&[line(2, Taken, -300)]), Some(2));
        assert_eq!(unseen(&[line(3, Taken, -1)]), Some(3));
        assert_eq!(unseen(&[line(4, Taken, -1)]), Some(4));
    }

    #[test]
    fn a_choice_says_what_it_must() {
        use SettlementDifferenceChoice::{LeaveOut, Take};
        // What is wrong with a choice about `waiting` minutes of which `offered` were offered.
        let wrong = |choice, reason: Option<&str>, accepted_minutes, waiting, offered| {
            let input = SettlementDifferenceInput {
                choice,
                reason: reason.map(str::to_owned),
                accepted_minutes,
                facts_key: String::new(),
            };
            let checked = check(&input, waiting, offered);
            checked.err().map(|mut error| {
                let detail = error.details.remove(0);
                format!("{} {}", detail.field, detail.code)
            })
        };
        let is = |text: &str| Some(text.to_owned());
        let why = Some("Settled in cash already");
        assert_eq!(wrong(Take, None, None, 0, 0), None);
        assert_eq!(wrong(LeaveOut, why, None, 0, 0), None);
        assert_eq!(wrong(LeaveOut, why, None, 60, 60), None);
        assert_eq!(
            wrong(LeaveOut, Some("  "), None, 0, 0),
            is("reason REQUIRED")
        );
        assert_eq!(
            wrong(LeaveOut, Some("too short"), None, 0, 0),
            is("reason LENGTH")
        );
        let long = "x".repeat(MAX_REASON + 1);
        assert_eq!(
            wrong(LeaveOut, Some(&long), None, 0, 0),
            is("reason LENGTH")
        );
        for (choice, minutes, waiting, code) in [
            (LeaveOut, Some(5), 60, "NOT_ALLOWED"),
            (Take, Some(5), 0, "NOT_ALLOWED"),
            (Take, None, 60, "REQUIRED"),
            (Take, Some(61), 60, "INVALID_VALUE"),
            (Take, Some(-1), 60, "INVALID_VALUE"),
        ] {
            let said = wrong(choice, why, minutes, waiting, waiting);
            assert_eq!(said, is(&format!("accepted_minutes {code}")));
        }
        assert_eq!(wrong(Take, None, Some(60), 60, 60), None);
        // Other overtime than offered needs a reason, as on the sheet.
        assert_eq!(wrong(Take, None, Some(60), 60, 30), is("reason REQUIRED"));
        assert_eq!(wrong(Take, None, Some(0), 60, 60), is("reason REQUIRED"));
        assert_eq!(wrong(Take, why, Some(0), 60, 60), None);
    }
}
