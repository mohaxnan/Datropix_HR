//! The payment page of a locked run (card T-0261, slice 1): its salaries by way of payment, with the transfers of each and
//! how the sums lead to the net of the run. Read only; what is changed is in [`crate::transfers`] and [`crate::payments`].
//!
//! - Every salary to pay is in exactly one block. One that is paid or in a transfer stays in the block of that transfer, whatever
//!   his file says today; any other is where his file puts him now ([`way_of`], the one place that decides it).
//! - Without salaries below zero, carried to a later month or taken over from an earlier one, the blocks add up to the net of
//!   the run. Each of these parts is shown beside the sum.
//! - A month that an end-of-service settlement took has no payslip in a locked run, so it is in no block either.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, Money};
use people::payroll::BankFacts;
use people::payroll_details::SalaryDestination;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::conflict;
use crate::payments::{
    Amount, RunPaymentState, RunPaymentSum, SalaryPaymentStatus, amounts_of, summary_of,
};
use crate::payslips::PayslipEmployee;
use crate::runs::PayrollRun;
use crate::transfers::{PayrollTransfer, Rights, live_of_run, way_recorded};

/// How a salary of a run is paid (T-0261). WAGE_FILE: to his account in the Kingdom, registered in the social insurance; so is
/// one whose registration is not recorded. DIRECT: to his account in the Kingdom, recorded as not registered. ABROAD: to an
/// account abroad. PAYROLL_CARD. CASH. NO_WAY: his account is not complete; he is paid once it is. CHEQUE: only salaries
/// recorded so before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryPaymentWay {
    WageFile,
    Direct,
    PayrollCard,
    Abroad,
    Cash,
    NoWay,
    Cheque,
}

impl SalaryPaymentWay {
    pub(crate) const fn db_value(self) -> &'static str {
        match self {
            SalaryPaymentWay::WageFile => "WAGE_FILE",
            SalaryPaymentWay::Direct => "DIRECT",
            SalaryPaymentWay::PayrollCard => "PAYROLL_CARD",
            SalaryPaymentWay::Abroad => "ABROAD",
            SalaryPaymentWay::Cash => "CASH",
            SalaryPaymentWay::NoWay => "NO_WAY",
            SalaryPaymentWay::Cheque => "CHEQUE",
        }
    }

    pub(crate) fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "WAGE_FILE" => Ok(SalaryPaymentWay::WageFile),
            "DIRECT" => Ok(SalaryPaymentWay::Direct),
            "PAYROLL_CARD" => Ok(SalaryPaymentWay::PayrollCard),
            "ABROAD" => Ok(SalaryPaymentWay::Abroad),
            "CASH" => Ok(SalaryPaymentWay::Cash),
            _ => Err(sqlx::Error::Decode("unknown way of payment".into())),
        }
    }

    /// A transfer can be made of it.
    pub(crate) const fn can_be_transferred(self) -> bool {
        !matches!(self, SalaryPaymentWay::NoWay | SalaryPaymentWay::Cheque)
    }
}

/// NOT_PAID: nobody is paid yet. PARTLY: some are paid, somebody is not or says that nothing arrived. PAID: everybody is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentBlockState {
    NotPaid,
    Partly,
    Paid,
}

/// What stands in the way of a payment; it is repaired in the employee's file. NO_ACCOUNT: no account, or not complete.
/// NO_ID_NUMBER: the bank file leaves him out. REGISTRATION_UNKNOWN: nobody recorded whether he is registered in the social
/// insurance. OTHER_WAY_NOW: he is in a prepared transfer, and his file names another way by now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentProblem {
    NoAccount,
    NoIdNumber,
    RegistrationUnknown,
    OtherWayNow,
}

/// A salary of a block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PaymentBlockPerson {
    pub payslip_id: Uuid,
    /// Send it back as `expected_version`, as in RunPaymentItem.
    pub version: i32,
    /// The run of the payslip; of an earlier month not the one that was asked for.
    pub run_id: Uuid,
    /// The month of the payslip, `YYYY-MM`.
    pub month: String,
    pub employee: PayslipEmployee,
    pub amount: Money,
    pub status: SalaryPaymentStatus,
    /// The live transfer that has it. Null: it is still open, or it was recorded before there were transfers.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub transfer_id: Option<Uuid>,
    pub problems: Vec<PaymentProblem>,
    /// The caller's own salary: somebody else pays it.
    pub is_own: bool,
}

/// The salaries of a run with one way of payment. Always `to_pay` = `paid` + `not_received` + `prepared` + `rest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPaymentBlock {
    pub way: SalaryPaymentWay,
    pub state: PaymentBlockState,
    pub to_pay: RunPaymentSum,
    /// Paid, whether the employee answered or not.
    pub paid: RunPaymentSum,
    /// Recorded as paid, but these employees say that nothing arrived.
    pub not_received: RunPaymentSum,
    /// In a prepared transfer, not paid yet.
    pub prepared: RunPaymentSum,
    /// Neither paid nor in a transfer.
    pub rest: RunPaymentSum,
    /// By employee code.
    pub people: Vec<PaymentBlockPerson>,
    /// The live ones, the newest first. The cancelled ones are in listPayrollTransfers.
    pub transfers: Vec<PayrollTransfer>,
    /// The caller may prepare a transfer of this block or mark it paid now. False for NO_WAY and CHEQUE, for CASH without the
    /// recorded exemption, and when nobody but himself is in `rest`.
    pub may_transfer: bool,
}

/// How the blocks lead to the net of the run: `blocks` = `net_total` − `below_zero` − `with_later` + `earlier`. Without the last
/// three it is the net.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PaymentBlockTotals {
    pub blocks: RunPaymentSum,
    pub net_total: Money,
    /// Net pay below zero: the amount is the negative sum.
    pub below_zero: RunPaymentSum,
    /// They go with a later salary.
    pub with_later: RunPaymentSum,
    /// Unpaid salaries of earlier months that are paid with this run.
    pub earlier: RunPaymentSum,
}

/// The payment page of a locked run (T-0261). Every salary to pay is in exactly one block, and in one live transfer at most.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPaymentBlocks {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// Of the whole run, as in RunPaymentSummary. NOT_TRACKED: no blocks.
    pub state: RunPaymentState,
    pub totals: PaymentBlockTotals,
    /// Those that have somebody, in the order of SalaryPaymentWay.
    pub blocks: Vec<RunPaymentBlock>,
}

/// How one person is paid by what his file says now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WayNow {
    pub(crate) way: SalaryPaymentWay,
    has_id_number: bool,
    registered: Option<bool>,
}

/// The one place that decides the way of a salary. Who is not recorded as unregistered goes into the file of wages: it is what
/// most are paid with, and a missing record is said beside him.
fn way_of(
    destination: SalaryDestination,
    account_complete: bool,
    registered: Option<bool>,
) -> SalaryPaymentWay {
    match destination {
        SalaryDestination::Cash => SalaryPaymentWay::Cash,
        _ if !account_complete => SalaryPaymentWay::NoWay,
        SalaryDestination::PayrollCard => SalaryPaymentWay::PayrollCard,
        SalaryDestination::ForeignBankAccount => SalaryPaymentWay::Abroad,
        SalaryDestination::BankAccountKsa if registered == Some(false) => SalaryPaymentWay::Direct,
        SalaryDestination::BankAccountKsa => SalaryPaymentWay::WageFile,
    }
}

/// The way of each of `employees` in a run whose month starts on `month`.
pub(crate) async fn ways_of(
    tx: &mut TenantTx,
    employees: &[Uuid],
    month: NaiveDate,
) -> Result<HashMap<Uuid, WayNow>, AppError> {
    let bank: HashMap<Uuid, BankFacts> = people::payroll::bank_facts(tx, employees).await?;
    let registered = people::payroll::registered_in(tx, employees, month).await?;
    Ok(bank
        .into_iter()
        .map(|(id, facts)| {
            let registered = registered.get(&id).copied().flatten();
            let now = WayNow {
                way: way_of(facts.destination, facts.account_complete, registered),
                has_id_number: facts.has_id_number,
                registered,
            };
            (id, now)
        })
        .collect())
}

/// What is to be repaired before he is paid; nothing once he is.
fn problems_of(
    status: SalaryPaymentStatus,
    way: SalaryPaymentWay,
    now: WayNow,
) -> Vec<PaymentProblem> {
    if status != SalaryPaymentStatus::Due {
        return Vec::new();
    }
    let by_bank = !matches!(now.way, SalaryPaymentWay::Cash | SalaryPaymentWay::NoWay);
    [
        (
            now.way == SalaryPaymentWay::NoWay,
            PaymentProblem::NoAccount,
        ),
        (by_bank && !now.has_id_number, PaymentProblem::NoIdNumber),
        (
            now.way == SalaryPaymentWay::WageFile && now.registered.is_none(),
            PaymentProblem::RegistrationUnknown,
        ),
        (now.way != way, PaymentProblem::OtherWayNow),
    ]
    .into_iter()
    .filter_map(|(found, problem)| found.then_some(problem))
    .collect()
}

fn block_of(
    way: SalaryPaymentWay,
    people: Vec<PaymentBlockPerson>,
    transfers: Vec<PayrollTransfer>,
    pays: bool,
) -> RunPaymentBlock {
    let mut block = RunPaymentBlock {
        way,
        state: PaymentBlockState::Partly,
        to_pay: RunPaymentSum::default(),
        paid: RunPaymentSum::default(),
        not_received: RunPaymentSum::default(),
        prepared: RunPaymentSum::default(),
        rest: RunPaymentSum::default(),
        people,
        transfers,
        may_transfer: false,
    };
    let mut others_wait = false;
    for person in &block.people {
        let amount = person.amount.halalas();
        let part = match person.status {
            SalaryPaymentStatus::HandedOver | SalaryPaymentStatus::Received => &mut block.paid,
            SalaryPaymentStatus::NotReceived => &mut block.not_received,
            SalaryPaymentStatus::Due | SalaryPaymentStatus::NothingToPay
                if person.transfer_id.is_some() =>
            {
                &mut block.prepared
            }
            SalaryPaymentStatus::Due | SalaryPaymentStatus::NothingToPay => {
                others_wait |= !person.is_own;
                &mut block.rest
            }
        };
        part.add(1, amount);
        block.to_pay.add(1, amount);
    }
    block.state = if block.paid.people == block.to_pay.people {
        PaymentBlockState::Paid
    } else if block.paid.people + block.not_received.people == 0 {
        PaymentBlockState::NotPaid
    } else {
        PaymentBlockState::Partly
    };
    block.may_transfer = pays && others_wait;
    block
}

/// The page of a LOCKED run, 409 RUN_NOT_LOCKED else. The caller checked the right to see the run.
pub(crate) async fn build(
    tx: &mut TenantTx,
    rights: &Rights,
    run: &PayrollRun,
) -> Result<RunPaymentBlocks, AppError> {
    let Some(stored) = run.payment else {
        return Err(conflict(
            "Payments can be recorded only after the payroll run is locked.",
            "status",
            "RUN_NOT_LOCKED",
        ));
    };
    if stored.state == RunPaymentState::NotTracked {
        return Ok(RunPaymentBlocks {
            run_id: run.id,
            month: run.month.clone(),
            state: stored.state,
            totals: PaymentBlockTotals {
                blocks: RunPaymentSum::default(),
                net_total: run.net_total,
                below_zero: RunPaymentSum::default(),
                with_later: RunPaymentSum::default(),
                earlier: RunPaymentSum::default(),
            },
            blocks: Vec::new(),
        });
    }
    let amounts = amounts_of(tx, run.id, None).await?;
    let summary = summary_of(&amounts);
    let here: Vec<Amount> = amounts
        .into_iter()
        .filter(|a| !a.goes_later() && a.status != SalaryPaymentStatus::NothingToPay)
        .collect();
    let transfers = live_of_run(tx, rights, run.id).await?;
    let transfer_ways: HashMap<Uuid, SalaryPaymentWay> =
        transfers.iter().map(|t| (t.id, t.way)).collect();
    let employees: Vec<Uuid> = here.iter().map(|a| a.employee_id).collect();
    let ways = ways_of(tx, &employees, run.period_start.as_naive()).await?;
    let facts: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(tx, &employees)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, PayslipEmployee::from(facts)))
        .collect();
    let mut people: BTreeMap<SalaryPaymentWay, Vec<PaymentBlockPerson>> = BTreeMap::new();
    for amount in here {
        let now = *ways
            .get(&amount.employee_id)
            .ok_or_else(AppError::internal)?;
        let of_transfer = amount
            .transfer_id
            .map(|id| {
                transfer_ways
                    .get(&id)
                    .copied()
                    .ok_or_else(AppError::internal)
            })
            .transpose()?;
        // Recorded before there were transfers: by how it was paid.
        let recorded = amount
            .payment
            .as_ref()
            .map(|payment| way_recorded(payment.fields.method(), now.way));
        let way = of_transfer.or(recorded).unwrap_or(now.way);
        people.entry(way).or_default().push(PaymentBlockPerson {
            payslip_id: amount.payslip_id,
            version: amount.version,
            run_id: amount.run_id,
            amount: Money::from_halalas(amount.net()),
            status: amount.status,
            transfer_id: amount.transfer_id,
            problems: problems_of(amount.status, way, now),
            is_own: rights.own == Some(amount.employee_id),
            employee: facts
                .get(&amount.employee_id)
                .cloned()
                .ok_or_else(AppError::internal)?,
            month: amount.month,
        });
    }
    let mut by_way: HashMap<SalaryPaymentWay, Vec<PayrollTransfer>> = HashMap::new();
    for transfer in transfers {
        by_way.entry(transfer.way).or_default().push(transfer);
    }
    let pays = rights.pays_in(run.pay_group_id);
    let blocks: Vec<RunPaymentBlock> = people
        .into_iter()
        .map(|(way, people)| {
            let allowed = way != SalaryPaymentWay::Cash || rights.cash;
            let pays = pays && allowed && way.can_be_transferred();
            block_of(way, people, by_way.remove(&way).unwrap_or_default(), pays)
        })
        .collect();
    let mut total = RunPaymentSum::default();
    for block in &blocks {
        total.add(block.to_pay.people, block.to_pay.amount.halalas());
    }
    Ok(RunPaymentBlocks {
        run_id: run.id,
        month: run.month.clone(),
        state: summary.state,
        totals: PaymentBlockTotals {
            blocks: total,
            net_total: run.net_total,
            below_zero: summary.below_zero,
            with_later: summary.with_later,
            earlier: summary.earlier.to_pay,
        },
        blocks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_of_a_person_gives_one_way() {
        use SalaryDestination::{BankAccountKsa, Cash, ForeignBankAccount, PayrollCard};
        for (destination, complete, registered, way) in [
            (BankAccountKsa, true, Some(true), SalaryPaymentWay::WageFile),
            (BankAccountKsa, true, None, SalaryPaymentWay::WageFile),
            (BankAccountKsa, true, Some(false), SalaryPaymentWay::Direct),
            (BankAccountKsa, false, Some(true), SalaryPaymentWay::NoWay),
            (
                PayrollCard,
                true,
                Some(false),
                SalaryPaymentWay::PayrollCard,
            ),
            (PayrollCard, false, None, SalaryPaymentWay::NoWay),
            (ForeignBankAccount, true, None, SalaryPaymentWay::Abroad),
            (ForeignBankAccount, false, None, SalaryPaymentWay::NoWay),
            (Cash, false, None, SalaryPaymentWay::Cash),
        ] {
            let found = way_of(destination, complete, registered);
            assert_eq!(found, way, "{destination:?} {complete} {registered:?}");
        }
    }

    #[test]
    fn what_is_missing_is_said_until_he_is_paid() {
        use SalaryPaymentStatus::{Due, HandedOver};
        use SalaryPaymentWay::{Direct, NoWay, WageFile};
        let now = |way, has_id_number, registered| WayNow {
            way,
            has_id_number,
            registered,
        };
        assert_eq!(
            problems_of(Due, WageFile, now(WageFile, true, Some(true))),
            []
        );
        assert_eq!(
            problems_of(Due, WageFile, now(WageFile, false, None)),
            [
                PaymentProblem::NoIdNumber,
                PaymentProblem::RegistrationUnknown
            ]
        );
        assert_eq!(
            problems_of(Due, Direct, now(NoWay, false, None)),
            [PaymentProblem::NoAccount, PaymentProblem::OtherWayNow]
        );
        assert_eq!(problems_of(HandedOver, Direct, now(NoWay, false, None)), []);
    }
}
