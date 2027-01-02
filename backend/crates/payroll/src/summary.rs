//! The summary of a run (card T-0244 slice 1): what an approver reads in one glance. The totals by group, one
//! line per item, the people and net per payment method, how many people are in and left out, and the previous
//! locked run of the same legal entity and pay group with the change. Everything is read from the stored payslips through the
//! code that already reads them ([`crate::columns`] for groups and items, [`crate::payslips::compare`] for the
//! people who came, left or changed, [`PaymentMethod`] for how a person is paid): nothing is calculated again,
//! so the summary adds up exactly to the run's totals. T-0244 S8 adds the people and net per salary destination
//! ([`PaymentDestination`]: the four destinations of the employee file + MISSING_ACCOUNT) and per kind of employment
//! (the contract that pays the run's last day).
//!
//! T-0278 S0: `in_run` = the same totals over the people the run pays, now and in the previous run, so that a held
//! salary does not stand in a cost nobody pays. The whole answer is of one calculation ([`crate::one_calculation`]).
//!
//! Who reads it: a holder of `payroll.run.read` (company-wide, as every run endpoint), and, as on the approval
//! request of the run (T-0206), a party to that request without the payroll right: its requester, whoever
//! decided or acted on it, and whoever it waits for now. They see the run's totals and counts only
//! (`breakdown_withheld`): no cost, `in_run`, item, payment method or previous run, which a few people could make one person's
//! pay. Anyone else: 403, also for an unknown run.

use access::Caller;
use db::TenantTx;
use kernel::{AppError, Money, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use crate::columns::{self, RunColumn, RunGroupTotals, RunOutsideItem, columns_with, totals_with};
use crate::group_rights::{GroupRight, may_on_run};
use crate::one_calculation::{Calculation, being_calculated};
use crate::payslips::{ComparisonChange, PaymentDestination, PaymentMethod, Payslip, compare};
use crate::run_people::RunPeople;
use crate::runs::{PayrollRun, RunStatus, load};
use crate::{Payroll, RUN_READ};
use people::contracts::EmploymentKind;

/// Every payment method, in the order of the summary.
const METHODS: [PaymentMethod; 2] = [PaymentMethod::BankTransfer, PaymentMethod::NoBankAccount];

/// The people of a run and the net paid to them by one payment method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummaryPaymentMethod {
    /// As on the payroll table: whether a bank account is on file today.
    pub method: PaymentMethod,
    /// Payslips of people paid so.
    pub people: i64,
    /// The sum of their net pay.
    pub net: Money,
}

/// The people of a run and the net paid to them by one salary destination (T-0244 S8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummaryDestination {
    /// As recorded on the employee today; MISSING_ACCOUNT = a bank destination without what the bank file needs.
    pub destination: PaymentDestination,
    pub people: i64,
    pub net: Money,
}

/// The people of a run and the net paid to them by kind of employment (T-0244 S8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummaryEmploymentKind {
    /// Of the contract that pays the run's last day (FULL_TIME without one).
    pub kind: EmploymentKind,
    pub people: i64,
    pub net: Money,
}

/// How many people the run pays and leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummaryCounts {
    /// People with a payslip in the run (= the run's `employee_count`).
    pub included: i64,
    /// Of `included`, the people the run does not pay, with a reason: `/v1/payroll/runs/{run_id}/exclusions`
    /// (T-0244 slice 7).
    pub left_out: i64,
}

/// The previous locked run of the same legal entity and pay group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummaryPrevious {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// Its people with a payslip.
    pub included: i64,
    /// Its totals by group, read as this run's.
    pub totals: RunGroupTotals,
    /// The totals of the people it paid (T-0278), as the summary's `in_run`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub in_run: RunGroupTotals,
    /// The cost of the people it paid (T-0278), as the summary's `net_plus_employer`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub net_plus_employer: Money,
}

/// This run minus the previous one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummaryChange {
    pub gross: Money,
    pub deductions: Money,
    pub net: Money,
    /// People with a payslip now minus then.
    pub included: i64,
    /// People paid now and not in the previous run.
    pub people_new: i64,
    /// People in the previous run and not paid now.
    pub people_removed: i64,
    /// People in both runs whose net or any item differs (a name joined into another one is no difference).
    pub people_changed: i64,
}

/// The summary of one calculated run (T-0244 slice 1). Integer halalas throughout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummary {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub status: RunStatus,
    /// When the figures were calculated (T-0278), as in getPayrollRunColumns: the whole answer is of this one calculation.
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub calculated_at: Option<Timestamp>,
    /// The totals by group: `fixed_pay` + `additions` = `gross`; `gross` − `deductions` = `net`; `employer` =
    /// the employer's share. Equal to the run's stored totals.
    pub totals: RunGroupTotals,
    /// The totals of the people the run pays (T-0278): `counts.included` − `counts.left_out` people. `totals` also has the
    /// people it leaves out: a held salary keeps its gross there. Null when `breakdown_withheld`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub in_run: Option<RunGroupTotals>,
    /// The cost of the people the run pays (T-0278), of `in_run`: its `cost`, without the loans paid out and not lowered by
    /// the installments taken back (T-0280). The employee's own share of the social insurance is one of the deductions, so it is
    /// not in this figure although the company pays it to the insurance. Null when `breakdown_withheld`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub net_plus_employer: Option<Money>,
    /// What was recorded in the run and is to be paid by hand outside it (T-0280), the amounts above zero: in no other figure of
    /// this answer. Null when `breakdown_withheld`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run: Option<Money>,
    /// What was recorded too much by hand, never below zero: as `outside_run_excess` of the run's columns. Null when
    /// `breakdown_withheld`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run_excess: Option<Money>,
    /// The items of `outside_run`, by code. Empty when there is none and when `breakdown_withheld`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run_items: Vec<RunOutsideItem>,
    /// Of `outside_run`, what belongs to the people the run leaves out (`counts.left_out`). Leaving somebody out stops his
    /// salary only: these amounts are outside the run, so nothing here holds them back. Null when `breakdown_withheld`. Always
    /// sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run_left_out: Option<Money>,
    /// One line per item (code and kind) of the run, as the run's columns: the amounts of a group add up to
    /// that group's total; `employee_count` = the people with the item.
    pub by_item: Vec<RunColumn>,
    /// Every payment method, in a fixed order, also with 0 people: the people add up to `counts.included`, the
    /// net to `totals.net`.
    pub by_payment_method: Vec<RunSummaryPaymentMethod>,
    /// T-0244 S8: every salary destination, in a fixed order, also with 0 people; adds up as `by_payment_method`.
    /// Empty when `breakdown_withheld`. Always sent (not required in the contract so that older clients and mocks
    /// stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub by_salary_destination: Vec<RunSummaryDestination>,
    /// T-0244 S8: FULL_TIME then PART_TIME, also with 0 people; adds up as `by_payment_method`. Empty when
    /// `breakdown_withheld`. Always sent (see `by_salary_destination`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub by_employment_kind: Vec<RunSummaryEmploymentKind>,
    pub counts: RunSummaryCounts,
    /// The latest LOCKED run of the same legal entity and pay group before this month; null for the first one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub previous: Option<RunSummaryPrevious>,
    /// This run minus `previous`; null when `previous` is.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub change: Option<RunSummaryChange>,
    /// True when the caller reads the run only as a party to its approval request (no `payroll.run.read`): then
    /// `by_item` and `by_payment_method` are empty and `previous` and `change` null, as an item or a method held by
    /// few people would show what one person is paid. `in_run` and `net_plus_employer` are null for the same
    /// reason. `totals` and `counts` are always sent.
    pub breakdown_withheld: bool,
}

/// Needs `payroll.run.read`, or to be a party to the run's approval request (see the module). 403 otherwise, also
/// for an unknown run of a caller without the right; 404 unknown run; 409 `status` NOT_CALCULATED for a DRAFT run.
///
/// With `people` every figure is of those people only, in this run and in the previous one (T-0280 S5). Not for a party to the
/// approval request: the totals of a few people are their pay (403).
pub async fn summary(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    people: &RunPeople,
) -> Result<RunSummary, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let payroll_reader = may_on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id).await?;
    let run = match run {
        Some(run) if payroll_reader || is_party(&mut tx, &run, caller).await? => run,
        None if payroll_reader => return Err(AppError::not_found()),
        _ => {
            tracing::info!(permission = %RUN_READ, "access denied: no right and no party to the run's approval");
            return Err(access::AccessDenied.into());
        }
    };
    if !payroll_reader && !people.everybody() {
        tracing::info!(permission = %RUN_READ, "access denied: a party to the run's approval filters its summary");
        return Err(access::AccessDenied.into());
    }
    // A party without the payroll right reads the run's totals and counts only (security review of #594).
    let found = build(&mut tx, run, !payroll_reader, people).await?;
    tx.commit().await?;
    Ok(found)
}

/// The summary of `run`, read in the caller's transaction without a permission check (the caller checked its own):
/// the endpoint above and the run summary PDF ([`crate::summary_pdf`], T-0244 S9). 409 `status` NOT_CALCULATED for
/// a DRAFT run.
pub(crate) async fn build(
    tx: &mut TenantTx,
    run: PayrollRun,
    breakdown_withheld: bool,
    people: &RunPeople,
) -> Result<RunSummary, AppError> {
    let run_id = run.id;
    let mut calculation = Calculation::read(tx, run_id).await?;
    // Of everybody: whether an item is fixed pay must not depend on whom is asked for.
    let items = columns::Groups::read(tx, &calculation.payslips).await?;
    people.keep(tx, &mut calculation).await?;
    let run = &calculation.run;
    if run.status == RunStatus::Draft {
        return Err(crate::conflict(
            "The run has no payslips yet: calculate it first.",
            "status",
            "NOT_CALCULATED",
        ));
    }
    let payslips = calculation.payslips.as_slice();
    let columns = columns_with(tx, &calculation, &items).await?;
    let groups = if breakdown_withheld {
        Groups::default()
    } else {
        groups_of(tx, payslips, run.period_end.as_naive()).await?
    };
    let previous_run = if breakdown_withheld {
        None
    } else {
        previous_locked(tx, run).await?
    };
    let previous = match previous_run {
        Some(mut previous) => {
            let items = columns::Groups::read(tx, &previous.payslips).await?;
            people.keep(tx, &mut previous).await?;
            let totals = totals_with(&previous, &items);
            Some((previous, totals))
        }
        None => None,
    };
    let joined = crate::name_join::joined_codes(tx).await?;
    let left_out = count(calculation.left_out.len());
    let included = count(payslips.len());
    let (previous, change) = match previous {
        None => (None, None),
        Some((previous, (previous_totals, previous_in_run))) => {
            let (previous_run, previous_slips) = (previous.run, previous.payslips);
            // The people who came, left or changed: the comparison of the run page, the joined names counted as one.
            let rename = |slips: &[Payslip]| -> Vec<Payslip> {
                let mut slips = slips.to_vec();
                for line in slips.iter_mut().flat_map(|slip| &mut slip.lines) {
                    if let Some(code) = joined.get(&line.code) {
                        line.code.clone_from(code);
                    }
                }
                slips
            };
            let compared = compare(
                run,
                Some(previous_run.id),
                previous_run.period_start.as_naive(),
                &rename(&previous_slips),
                &rename(payslips),
            );
            let people = |change: ComparisonChange| {
                count(
                    compared
                        .items
                        .iter()
                        .filter(|item| item.change == change)
                        .count(),
                )
            };
            let then = count(previous_slips.len());
            let minus =
                |now: Money, then: Money| Money::from_halalas(now.halalas() - then.halalas());
            (
                Some(RunSummaryPrevious {
                    run_id: previous_run.id,
                    month: previous_run.month,
                    included: then,
                    totals: previous_totals,
                    in_run: previous_in_run,
                    net_plus_employer: previous_in_run.net_plus_employer(),
                }),
                Some(RunSummaryChange {
                    gross: minus(columns.totals.gross, previous_totals.gross),
                    deductions: minus(columns.totals.deductions, previous_totals.deductions),
                    net: compared.net_difference,
                    included: included - then,
                    people_new: people(ComparisonChange::New),
                    people_removed: people(ComparisonChange::Removed),
                    people_changed: people(ComparisonChange::Changed),
                }),
            )
        }
    };
    let in_run = (!breakdown_withheld).then_some(columns.totals_in_run);
    Ok(RunSummary {
        run_id,
        month: run.month.clone(),
        status: run.status,
        calculated_at: run.calculated_at,
        totals: columns.totals,
        in_run,
        net_plus_employer: in_run.map(|paid| paid.net_plus_employer()),
        outside_run: (!breakdown_withheld).then_some(columns.outside_run_total),
        outside_run_excess: (!breakdown_withheld).then_some(columns.outside_run_excess),
        outside_run_items: if breakdown_withheld {
            Vec::new()
        } else {
            columns.outside_run
        },
        outside_run_left_out: (!breakdown_withheld).then_some(columns.outside_run_left_out),
        by_item: if breakdown_withheld {
            Vec::new()
        } else {
            columns.columns
        },
        by_payment_method: groups.methods,
        by_salary_destination: groups.destinations,
        by_employment_kind: groups.kinds,
        counts: RunSummaryCounts { included, left_out },
        previous,
        change,
        breakdown_withheld,
    })
}

/// Is the caller a party to the run's (latest) approval request: its requester, whoever decided or acted on it,
/// or whoever it waits for now?
async fn is_party(
    tx: &mut TenantTx,
    run: &PayrollRun,
    caller: &Caller<'_>,
) -> Result<bool, AppError> {
    let Some(request) = run.approval_request_id else {
        return Ok(false);
    };
    let me = caller.principal.membership_id;
    if approvals::requests::is_party(tx, request, me).await? == Some(true) {
        return Ok(true);
    }
    Ok(approvals::requests::waiting_for(tx, &[request])
        .await?
        .get(&request)
        .is_some_and(|members| members.contains(&me)))
}

/// The people and net per payment method, salary destination and kind of employment.
#[derive(Debug, Default)]
struct Groups {
    methods: Vec<RunSummaryPaymentMethod>,
    destinations: Vec<RunSummaryDestination>,
    kinds: Vec<RunSummaryEmploymentKind>,
}

/// [`Groups`] of the payslips: the method as the payroll table shows it (T-0198), from the person's destination
/// today; the kind of the contract on `last_day`.
async fn groups_of(
    tx: &mut TenantTx,
    payslips: &[Payslip],
    last_day: chrono::NaiveDate,
) -> Result<Groups, AppError> {
    let ids: Vec<Uuid> = payslips.iter().map(|slip| slip.employee_id).collect();
    let facts = people::payroll::pay_facts(tx, &ids, last_day).await?;
    let read: Vec<(PaymentDestination, EmploymentKind, Money)> = payslips
        .iter()
        .map(|slip| {
            let person = facts.get(&slip.employee_id);
            let destination = person.map_or(PaymentDestination::MissingAccount, |p| {
                PaymentDestination::of(p.salary_destination, p.account_complete)
            });
            let kind = person.map_or(EmploymentKind::FullTime, |p| p.employment_kind);
            (destination, kind, slip.net_amount)
        })
        .collect();
    Ok(Groups {
        methods: group_by_method(read.iter().map(|(to, _, net)| (to.method(), *net))),
        destinations: group_by(
            &PaymentDestination::ALL,
            read.iter().map(|(to, _, net)| (*to, *net)),
        )
        .into_iter()
        .map(|(destination, people, net)| RunSummaryDestination {
            destination,
            people,
            net,
        })
        .collect(),
        kinds: group_by(
            &[EmploymentKind::FullTime, EmploymentKind::PartTime],
            read.iter().map(|(_, kind, net)| (*kind, *net)),
        )
        .into_iter()
        .map(|(kind, people, net)| RunSummaryEmploymentKind { kind, people, net })
        .collect(),
    })
}

/// (key, people, net) for every key of `keys` in its order, from (key, net) per payslip.
fn group_by<K: Copy + PartialEq>(
    keys: &[K],
    payslips: impl Iterator<Item = (K, Money)>,
) -> Vec<(K, i64, Money)> {
    let mut groups: Vec<(K, i64, Money)> = keys
        .iter()
        .map(|key| (*key, 0, Money::from_halalas(0)))
        .collect();
    for (key, net) in payslips {
        if let Some(group) = groups.iter_mut().find(|group| group.0 == key) {
            group.1 += 1;
            group.2 = Money::from_halalas(group.2.halalas() + net.halalas());
        }
    }
    groups
}

/// Every method of [`METHODS`] with its people and net, from (method, net) per payslip.
fn group_by_method(
    payslips: impl Iterator<Item = (PaymentMethod, Money)>,
) -> Vec<RunSummaryPaymentMethod> {
    let mut groups: Vec<RunSummaryPaymentMethod> = METHODS
        .iter()
        .map(|method| RunSummaryPaymentMethod {
            method: *method,
            people: 0,
            net: Money::from_halalas(0),
        })
        .collect();
    for (method, net) in payslips {
        if let Some(group) = groups.iter_mut().find(|group| group.method == method) {
            group.people += 1;
            group.net = Money::from_halalas(group.net.halalas() + net.halalas());
        }
    }
    groups
}

/// The latest LOCKED run of the run's legal entity and pay group (T-0250 S1) before its month, with its figures. One
/// that was opened again while it was read is no "before" any more: the search starts again, a few times.
async fn previous_locked(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Option<Calculation>, AppError> {
    for _ in 0..3 {
        let id: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start < $3 \
               AND status = 'LOCKED' AND pay_group_id = $4 ORDER BY period_start DESC LIMIT 1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.legal_entity_id)
        .bind(run.period_start.as_naive())
        .bind(run.pay_group_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(crate::query_failed("find the previous locked run"))?;
        let Some(id) = id else {
            return Ok(None);
        };
        let found = Calculation::read(tx, id).await?;
        if found.run.status == RunStatus::Locked {
            return Ok(Some(found));
        }
    }
    Err(being_calculated())
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_destination_and_kind_is_listed_and_adds_up() {
        let money = Money::from_halalas;
        let slips = [
            (PaymentDestination::PayrollCard, money(300)),
            (PaymentDestination::Cash, money(200)),
            (PaymentDestination::PayrollCard, money(100)),
        ];
        let groups = group_by(&PaymentDestination::ALL, slips.into_iter());
        assert_eq!(
            groups
                .iter()
                .map(|(to, people, net)| (*to, *people, net.halalas()))
                .collect::<Vec<_>>(),
            [
                (PaymentDestination::BankAccountKsa, 0, 0),
                (PaymentDestination::PayrollCard, 2, 400),
                (PaymentDestination::ForeignBankAccount, 0, 0),
                (PaymentDestination::Cash, 1, 200),
                (PaymentDestination::MissingAccount, 0, 0),
            ]
        );
        // A payroll card is paid by the bank file; cash and a missing account are not.
        assert_eq!(
            PaymentDestination::PayrollCard.method(),
            PaymentMethod::BankTransfer
        );
        assert_eq!(
            PaymentDestination::Cash.method(),
            PaymentMethod::NoBankAccount
        );
        assert_eq!(
            PaymentDestination::MissingAccount.method(),
            PaymentMethod::NoBankAccount
        );
        let kinds = group_by(
            &[EmploymentKind::FullTime, EmploymentKind::PartTime],
            [(EmploymentKind::PartTime, money(5))].into_iter(),
        );
        assert_eq!(
            kinds
                .iter()
                .map(|(kind, people, _)| (*kind, *people))
                .collect::<Vec<_>>(),
            [(EmploymentKind::FullTime, 0), (EmploymentKind::PartTime, 1)]
        );
    }

    #[test]
    fn every_method_is_listed_and_the_people_and_net_add_up() {
        let money = Money::from_halalas;
        let none = group_by_method(std::iter::empty());
        assert_eq!(
            none.iter()
                .map(|g| (g.method, g.people, g.net.halalas()))
                .collect::<Vec<_>>(),
            [
                (PaymentMethod::BankTransfer, 0, 0),
                (PaymentMethod::NoBankAccount, 0, 0)
            ]
        );
        let slips = [
            (PaymentMethod::NoBankAccount, money(-9)),
            (PaymentMethod::BankTransfer, money(1_000_001)),
            (PaymentMethod::BankTransfer, money(2)),
        ];
        let groups = group_by_method(slips.into_iter());
        assert_eq!(
            groups
                .iter()
                .map(|g| (g.method, g.people, g.net.halalas()))
                .collect::<Vec<_>>(),
            [
                (PaymentMethod::BankTransfer, 2, 1_000_003),
                (PaymentMethod::NoBankAccount, 1, -9)
            ]
        );
        assert_eq!(groups.iter().map(|g| g.people).sum::<i64>(), 3);
    }
}
