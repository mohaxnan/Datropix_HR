//! The summary of a run (card T-0244 slice 1): what an approver reads in one glance. The totals by group, one
//! line per item, the people and net per payment method, how many people are in and left out, and the previous
//! locked run of the same legal entity with the change. Everything is read from the stored payslips through the
//! code that already reads them ([`crate::columns`] for groups and items, [`crate::payslips::compare`] for the
//! people who came, left or changed, [`PaymentMethod`] for how a person is paid): nothing is calculated again,
//! so the summary adds up exactly to the run's totals.
//!
//! Who reads it: a holder of `payroll.run.read` (company-wide, as every run endpoint), and, as on the approval
//! request of the run (T-0206), a party to that request without the payroll right: its requester, whoever
//! decided or acted on it, and whoever it waits for now. They see the run's totals and counts only
//! (`breakdown_withheld`): no item, payment method or previous run, which a few people could make one person's
//! pay. Anyone else: 403, also for an unknown run.

use access::{Caller, Target};
use db::TenantTx;
use kernel::{AppError, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::columns::{RunColumn, RunGroupTotals, columns_in, totals_in};
use crate::payslips::{ComparisonChange, PaymentMethod, Payslip, compare, payslips_of};
use crate::runs::{PayrollRun, RunStatus, load};
use crate::{Payroll, RUN_READ};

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

/// How many people the run pays and leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunSummaryCounts {
    /// People with a payslip in the run (= the run's `employee_count`).
    pub included: i64,
    /// People of the legal entity the run does not pay, with a reason. Always 0 until the reasons are stored
    /// on the run (T-0244 slice 7); the field is there already.
    pub left_out: i64,
}

/// The previous locked run of the same legal entity.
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
    /// The totals by group: `fixed_pay` + `additions` = `gross`; `gross` − `deductions` = `net`; `employer` =
    /// the employer's share. Equal to the run's stored totals.
    pub totals: RunGroupTotals,
    /// One line per item (code and kind) of the run, as the run's columns: the amounts of a group add up to
    /// that group's total; `employee_count` = the people with the item.
    pub by_item: Vec<RunColumn>,
    /// Every payment method, in a fixed order, also with 0 people: the people add up to `counts.included`, the
    /// net to `totals.net`.
    pub by_payment_method: Vec<RunSummaryPaymentMethod>,
    pub counts: RunSummaryCounts,
    /// The latest LOCKED run of the same legal entity before this month; null for the first one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub previous: Option<RunSummaryPrevious>,
    /// This run minus `previous`; null when `previous` is.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub change: Option<RunSummaryChange>,
    /// True when the caller reads the run only as a party to its approval request (no `payroll.run.read`): then
    /// `by_item` and `by_payment_method` are empty and `previous` and `change` null, as an item or a method held by
    /// few people would show what one person is paid. `totals` and `counts` are always sent.
    pub breakdown_withheld: bool,
}

/// Needs `payroll.run.read`, or to be a party to the run's approval request (see the module). 403 otherwise, also
/// for an unknown run of a caller without the right; 404 unknown run; 409 `status` NOT_CALCULATED for a DRAFT run.
pub async fn summary(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunSummary, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let payroll_reader = caller
        .access
        .grants(&mut tx, &caller.principal, RUN_READ)
        .await?
        .covers(&caller.principal, &Target::Tenant);
    let run = load(&mut tx, run_id).await?;
    let run = match run {
        Some(run) if payroll_reader || is_party(&mut tx, &run, caller).await? => run,
        None if payroll_reader => return Err(AppError::not_found()),
        _ => {
            tracing::info!(permission = %RUN_READ, "access denied: no right and no party to the run's approval");
            return Err(access::AccessDenied.into());
        }
    };
    if run.status == RunStatus::Draft {
        return Err(crate::conflict(
            "The run has no payslips yet: calculate it first.",
            "status",
            "NOT_CALCULATED",
        ));
    }
    let payslips = payslips_of(&mut tx, run_id, None).await?;
    let columns = columns_in(&mut tx, run_id, &payslips).await?;
    // A party without the payroll right reads the run's totals and counts only (security review of #594).
    let breakdown_withheld = !payroll_reader;
    let by_payment_method = if breakdown_withheld {
        Vec::new()
    } else {
        by_payment_method(&mut tx, &payslips).await?
    };
    let previous_run = if breakdown_withheld {
        None
    } else {
        previous_locked(&mut tx, &run).await?
    };
    let previous = match previous_run {
        Some(previous) => {
            let slips = payslips_of(&mut tx, previous.id, None).await?;
            let totals = totals_in(&mut tx, &slips).await?;
            Some((previous, slips, totals))
        }
        None => None,
    };
    let joined = crate::name_join::joined_codes(&mut tx).await?;
    tx.commit().await?;
    let included = count(payslips.len());
    let (previous, change) = match previous {
        None => (None, None),
        Some((previous_run, previous_slips, previous_totals)) => {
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
                &run,
                Some(previous_run.id),
                previous_run.period_start.as_naive(),
                &rename(&previous_slips),
                &rename(&payslips),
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
    Ok(RunSummary {
        run_id,
        month: run.month,
        status: run.status,
        totals: columns.totals,
        by_item: if breakdown_withheld {
            Vec::new()
        } else {
            columns.columns
        },
        by_payment_method,
        counts: RunSummaryCounts {
            included,
            left_out: 0,
        },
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

/// The people and net per payment method, as the payroll table shows the method (T-0198).
async fn by_payment_method(
    tx: &mut TenantTx,
    payslips: &[Payslip],
) -> Result<Vec<RunSummaryPaymentMethod>, AppError> {
    let ids: Vec<Uuid> = payslips.iter().map(|slip| slip.employee_id).collect();
    let banked: std::collections::HashSet<Uuid> = people::payroll::row_facts(tx, &ids)
        .await?
        .into_iter()
        .filter(|facts| facts.has_iban)
        .map(|facts| facts.employee_id)
        .collect();
    Ok(group_by_method(payslips.iter().map(|slip| {
        let method = if banked.contains(&slip.employee_id) {
            PaymentMethod::BankTransfer
        } else {
            PaymentMethod::NoBankAccount
        };
        (method, slip.net_amount)
    })))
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

/// The latest LOCKED run of the run's legal entity before its month.
async fn previous_locked(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Option<PayrollRun>, AppError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start < $3 \
           AND status = 'LOCKED' ORDER BY period_start DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.legal_entity_id)
    .bind(run.period_start.as_naive())
    .fetch_optional(&mut **tx)
    .await
    .map_err(crate::query_failed("find the previous locked run"))?;
    match id {
        Some(id) => load(tx, id).await,
        None => Ok(None),
    }
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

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
