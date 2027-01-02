//! What skipping one loan month, taking the skip back and changing one amount do to a schedule, and where a new plan may
//! put an installment (pure, card T-0279 S1). [`crate::month_changes`] and [`crate::lifecycle`] read, lock and save.

use std::collections::BTreeSet;

use chrono::{Months, NaiveDate};
use kernel::AppError;
use uuid::Uuid;

use crate::lifecycle::NewRow;
use crate::loans::{InstallmentStatus, Loan, parse_month};
use crate::schedule::{Planned, add_months, month_start};
use crate::{PayRun, conflict, invalid};

/// 409: the installment is held by a run that was sent, approved or locked.
pub const IN_PAYROLL: &str = "IN_PAYROLL";
/// 409: the month's run was sent, approved, locked or skipped.
pub const MONTH_CLOSED: &str = "MONTH_CLOSED";
/// 409: no run will take this month alone any more, so the next one would take two installments.
pub const MONTH_PASSED: &str = "MONTH_PASSED";
/// 409: the month reads 0; undo the skip before its amount is changed.
pub const MONTH_SKIPPED: &str = "MONTH_SKIPPED";
/// 409: a month added by this skip was skipped again.
pub const UNDO_LATER_FIRST: &str = "UNDO_LATER_FIRST";
/// 409: the month added for the skip was taken, settled or rescheduled.
pub const UNDO_TOO_LATE: &str = "UNDO_TOO_LATE";
/// 409: another installment stands in that month.
pub const MONTH_HAS_INSTALLMENT: &str = "MONTH_HAS_INSTALLMENT";
/// 409: nothing after the last installment can take the difference.
pub const LAST_INSTALLMENT: &str = "LAST_INSTALLMENT";
/// 409: the last installment would fall to zero or below.
pub const LAST_INSTALLMENT_TOO_SMALL: &str = "LAST_INSTALLMENT_TOO_SMALL";

/// An open installment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Open {
    pub seq: i32,
    pub month: NaiveDate,
    pub amount: i64,
    run: Option<Uuid>,
    postponed_from: Option<NaiveDate>,
    /// The skip it was added for.
    pub skip: Option<Uuid>,
}

impl Open {
    fn again(self) -> NewRow {
        NewRow {
            month: self.month,
            amount: self.amount,
            postponed_from: self.postponed_from,
            added_by_skip: self.skip,
        }
    }
}

/// A stored skip that is not undone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Skip {
    pub id: Uuid,
    pub month: NaiveDate,
    pub amount: i64,
    /// The skip its installment had been added for.
    pub source: Option<Uuid>,
    pub counted: bool,
    /// The month added for it was skipped again.
    pub skipped_again: bool,
}

/// What a change is planned on.
#[derive(Debug, Default)]
pub(crate) struct Schedule {
    /// By month then seq.
    pub open: Vec<Open>,
    /// The months with a deducted, settled or forgiven installment.
    closed: BTreeSet<NaiveDate>,
    /// The months the schedule shows as 0.
    skipped: BTreeSet<NaiveDate>,
    /// The cancelled installments of those months.
    gone: BTreeSet<i32>,
    pub runs: Vec<PayRun>,
}

/// The rows a change cancels and the ones it writes. Every other row stays as it is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Change {
    pub cancel: Vec<i32>,
    pub write: Vec<NewRow>,
}

fn in_payroll() -> AppError {
    conflict(
        "A payroll run that was sent for approval holds this installment.",
        "installment_seq",
        IN_PAYROLL,
    )
}

pub(crate) fn month_closed() -> AppError {
    conflict(
        "The payroll of this month was sent, approved, locked or skipped; the loan's installment for it cannot change.",
        "month",
        MONTH_CLOSED,
    )
}

fn later_first() -> AppError {
    conflict(
        "A month added at the end was skipped too. Undo that later skip first.",
        "skip_id",
        UNDO_LATER_FIRST,
    )
}

fn takes(last: i64, difference: i64) -> Result<i64, AppError> {
    match last.checked_add(difference) {
        Some(amount) if amount >= 1 => Ok(amount),
        _ => Err(conflict(
            "The last installment takes the difference and would fall to zero or below.",
            "amount",
            LAST_INSTALLMENT_TOO_SMALL,
        )),
    }
}

/// The runs of `month` that count: a trial run is never sent or paid and closes nothing.
fn runs_of(runs: &[PayRun], month: NaiveDate) -> impl Iterator<Item = &PayRun> {
    runs.iter()
        .filter(move |run| !run.trial && run.month == month)
}

/// May a new plan put an installment into `month`? Not when its run was sent, approved, locked or skipped, and not when
/// it has no run and a later one is closed: that one would find the installment as left over.
pub(crate) fn takes_installments(runs: &[PayRun], month: NaiveDate) -> bool {
    let mut own = runs_of(runs, month).peekable();
    if own.peek().is_some() {
        return own.all(|run| run.open);
    }
    let mut runs = runs.iter();
    !runs.any(|run| !run.trial && !run.open && run.month > month)
}

/// The first month from `from` on that takes installments.
pub(crate) fn first_open_month(runs: &[PayRun], from: NaiveDate) -> NaiveDate {
    let mut month = month_start(from);
    while !takes_installments(runs, month) {
        month = add_months(month, 1);
    }
    month
}

/// `planned`, one month after the other, round the months that take none.
pub(crate) fn round_closed_months(planned: Vec<Planned>, runs: &[PayRun]) -> Vec<Planned> {
    let mut next = None;
    let planned = planned.into_iter();
    planned
        .map(|row| {
            let due_month = first_open_month(runs, next.unwrap_or(row.due_month));
            next = Some(add_months(due_month, 1));
            Planned { due_month, ..row }
        })
        .collect()
}

/// Did a run that was sent and not locked yet leave the free installment of `month` for later? It counted it as left
/// over, so a new plan leaves it where it is until that run is locked or comes back.
pub(crate) fn left_by_a_sent_run(runs: &[PayRun], month: NaiveDate) -> bool {
    let mut later = runs
        .iter()
        .filter(|run| !run.trial && run.sent && run.month >= month);
    later.next().is_some() && !takes_installments(runs, month)
}

impl Schedule {
    pub fn of(loan: &Loan, runs: Vec<PayRun>) -> Result<Self, AppError> {
        let skipped = loan.skipped_months.iter();
        let mut schedule = Schedule {
            skipped: skipped
                .filter_map(|skip| parse_month(&skip.month))
                .collect(),
            runs,
            ..Schedule::default()
        };
        for row in &loan.installments {
            let month = parse_month(&row.due_month).ok_or_else(AppError::internal)?;
            match row.status {
                InstallmentStatus::Scheduled => schedule.open.push(Open {
                    seq: row.seq,
                    month,
                    amount: row.amount.halalas(),
                    run: row.payroll_run_id,
                    postponed_from: row.postponed_from_month.as_deref().and_then(parse_month),
                    skip: row.added_by_skip_id,
                }),
                // Money paid early beside the installment of that month, which stands on its own.
                InstallmentStatus::Settled if row.early_payment => {}
                InstallmentStatus::Deducted
                | InstallmentStatus::Settled
                | InstallmentStatus::Forgiven => {
                    schedule.closed.insert(month);
                }
                InstallmentStatus::Cancelled => {
                    if schedule.skipped.contains(&month) {
                        schedule.gone.insert(row.seq);
                    }
                }
            }
        }
        schedule.open.sort_by_key(|row| (row.month, row.seq));
        Ok(schedule)
    }

    pub fn row(&self, seq: i32) -> Result<Open, AppError> {
        let mut open = self.open.iter();
        open.find(|row| row.seq == seq).copied().ok_or_else(|| {
            conflict(
                "This installment is not open any more.",
                "installment_seq",
                "NOT_OPEN",
            )
        })
    }

    /// The last month with an installment, open or closed.
    fn last_month(&self) -> Option<NaiveDate> {
        let open = self.open.last().map(|row| row.month);
        open.max(self.closed.last().copied())
    }

    fn closed_by_payroll(&self, month: NaiveDate) -> bool {
        runs_of(&self.runs, month).any(|run| !run.open)
    }

    /// (month, amount) of every open installment after `change`.
    pub fn open_after(&self, change: &Change) -> Vec<(NaiveDate, i64)> {
        let stays = self.open.iter();
        let stays = stays.filter(|row| !change.cancel.contains(&row.seq));
        let stays = stays.map(|row| (row.month, row.amount));
        stays
            .chain(change.write.iter().map(|row| (row.month, row.amount)))
            .collect()
    }

    /// 409 IN_PAYROLL when a run that is not open holds the row; PAYROLL_BUSY when a run took it just now.
    fn let_go(&self, row: &Open) -> Result<(), AppError> {
        let Some(holder) = row.run else { return Ok(()) };
        match self.runs.iter().find(|run| run.id == holder) {
            None => Err(crate::payroll_busy()),
            Some(run) if run.open => Ok(()),
            Some(_) => Err(in_payroll()),
        }
    }

    /// The change as it may be saved: nothing a sent run holds is touched, nothing is written into the month of such
    /// a run, and no month gets a second installment.
    fn checked(&self, change: Change) -> Result<Change, AppError> {
        for seq in &change.cancel {
            self.let_go(&self.row(*seq)?)?;
        }
        let mut written = change.write.iter();
        if written.any(|row| self.closed_by_payroll(row.month)) {
            return Err(month_closed());
        }
        for row in &change.write {
            let here = || self.open.iter().filter(|open| open.month == row.month);
            let stay = here().filter(|open| !change.cancel.contains(&open.seq));
            let new = change.write.iter().filter(|new| new.month == row.month);
            let after = stay.count() + new.count();
            if after > here().count() && (after > 1 || self.closed.contains(&row.month)) {
                return Err(conflict(
                    "Another installment of this loan stands in that month, so it would take two.",
                    "month",
                    MONTH_HAS_INSTALLMENT,
                ));
            }
        }
        Ok(change)
    }

    /// The month becomes empty; an installment of the same amount comes after the last month, linked to `skip`.
    pub fn skip(&self, seq: i32, skip: Uuid, exit: Option<NaiveDate>) -> Result<Change, AppError> {
        let row = self.row(seq)?;
        self.let_go(&row)?;
        if self.closed_by_payroll(row.month) {
            return Err(month_closed());
        }
        let to = add_months(self.last_month().ok_or_else(AppError::internal)?, 1);
        if exit.is_some_and(|end| to > month_start(end)) {
            return Err(conflict(
                "No installment may fall after the end-of-service date.",
                "installment_seq",
                "AFTER_EXIT",
            ));
        }
        self.checked(Change {
            cancel: vec![seq],
            write: vec![NewRow {
                month: to,
                added_by_skip: Some(skip),
                ..row.again()
            }],
        })
    }

    /// The skipped month gets its installment back; the added month goes and the months after it move one month
    /// earlier. What the added installment took from an amount change goes to the new last installment. Returns the
    /// change and the month that went.
    pub fn undo(&self, skip: &Skip, today: NaiveDate) -> Result<(Change, NaiveDate), AppError> {
        let Some(added) = self.open.iter().find(|row| row.skip == Some(skip.id)) else {
            return Err(if skip.skipped_again {
                later_first()
            } else {
                conflict(
                    "The month added for this skip was already deducted, settled or rescheduled.",
                    "skip_id",
                    UNDO_TOO_LATE,
                )
            });
        };
        if self.closed_by_payroll(skip.month) {
            return Err(month_closed());
        }
        let will_run = runs_of(&self.runs, skip.month).next().is_some();
        let mut runs = self.runs.iter();
        let later_run = runs.any(|run| !run.trial && run.month > skip.month);
        if !will_run && (later_run || skip.month < month_start(today)) {
            return Err(conflict(
                "The payroll of this month will not run any more, so the next one would take two installments.",
                "month",
                MONTH_PASSED,
            ));
        }
        // Only a skipped month AFTER the added one: moving back would put an installment into it. Every other skip
        // stays as it is.
        if self.skipped.iter().any(|month| *month > added.month) {
            return Err(later_first());
        }
        let mut change = Change {
            cancel: vec![added.seq],
            write: vec![NewRow {
                month: skip.month,
                amount: skip.amount,
                // Where it stood before an earlier postponement, not before this one.
                postponed_from: added.postponed_from.filter(|from| *from != skip.month),
                added_by_skip: skip.source,
            }],
        };
        for row in self.open.iter().filter(|row| row.month > added.month) {
            let earlier = row.month.checked_sub_months(Months::new(1));
            change.cancel.push(row.seq);
            change.write.push(NewRow {
                month: earlier.ok_or_else(AppError::internal)?,
                ..row.again()
            });
        }
        let difference = added.amount - skip.amount;
        if difference != 0 {
            let mut open = self.open.iter().rev();
            let stays = open.find(|row| !change.cancel.contains(&row.seq));
            let written = change.write.iter_mut().max_by_key(|row| row.month);
            let written = written.ok_or_else(AppError::internal)?;
            match stays {
                Some(last) if last.month >= written.month => {
                    let amount = takes(last.amount, difference)?;
                    change.cancel.push(last.seq);
                    change.write.push(NewRow {
                        amount,
                        ..last.again()
                    });
                }
                _ => written.amount = takes(written.amount, difference)?,
            }
        }
        Ok((self.checked(change)?, added.month))
    }

    /// Only the month and the last open installment change. Returns the change, the row before and the last month.
    pub fn amount(&self, seq: i32, amount: i64) -> Result<(Change, Open, NaiveDate), AppError> {
        if self.gone.contains(&seq) {
            return Err(conflict(
                "This month is skipped. Undo the skip first, then change its amount.",
                "installment_seq",
                MONTH_SKIPPED,
            ));
        }
        let row = self.row(seq)?;
        if amount == 0 {
            return Err(invalid("amount", "ZERO_IS_SKIP"));
        }
        if amount < 0 {
            return Err(invalid("amount", "OUT_OF_RANGE"));
        }
        if amount == row.amount {
            return Err(invalid("amount", "NOTHING_CHANGED"));
        }
        self.let_go(&row)?;
        if self.closed_by_payroll(row.month) {
            return Err(month_closed());
        }
        let last = *self.open.last().ok_or_else(AppError::internal)?;
        if last.seq == row.seq {
            return Err(conflict(
                "This is the last installment: nothing after it can take the difference. Change an earlier month, or \
                 reschedule the loan.",
                "installment_seq",
                LAST_INSTALLMENT,
            ));
        }
        if amount > self.open.iter().map(|row| row.amount).sum() {
            return Err(invalid("amount", "ABOVE_BALANCE"));
        }
        let change = Change {
            cancel: vec![row.seq, last.seq],
            write: vec![
                NewRow {
                    amount,
                    ..row.again()
                },
                NewRow {
                    amount: takes(last.amount, row.amount - amount)?,
                    ..last.again()
                },
            ],
        };
        Ok((self.checked(change)?, row, last.month))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: bool = true;
    const SENT: bool = false;

    fn m(n: u32) -> NaiveDate {
        add_months(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(), n - 1)
    }

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn run(n: u128, month: u32, open: bool) -> PayRun {
        PayRun {
            id: id(n),
            month: m(month),
            open,
            sent: !open,
            trial: false,
            bank_file: false,
        }
    }

    /// `amounts` from January 2027, seq from 1.
    fn schedule(amounts: &[i64]) -> Schedule {
        let rows = (1..).zip(amounts).map(|(seq, amount)| Open {
            seq,
            month: m(u32::try_from(seq).unwrap()),
            amount: *amount,
            run: None,
            postponed_from: None,
            skip: None,
        });
        Schedule {
            open: rows.collect(),
            ..Schedule::default()
        }
    }

    impl Schedule {
        /// The schedule after `change`, as the next read gives it.
        fn after(mut self, change: &Change) -> Self {
            let last = self.open.iter().map(|o| o.seq).max().unwrap().max(100);
            self.open.retain(|o| !change.cancel.contains(&o.seq));
            for (seq, row) in (last + 1..).zip(&change.write) {
                self.open.push(Open {
                    seq,
                    month: row.month,
                    amount: row.amount,
                    run: None,
                    postponed_from: row.postponed_from,
                    skip: row.added_by_skip,
                });
            }
            self.open.sort_by_key(|o| (o.month, o.seq));
            self
        }

        fn skipping(self, month: u32, skip: u128) -> (Self, Skip) {
            let row = *self.open.iter().find(|o| o.month == m(month)).unwrap();
            let change = self.skip(row.seq, id(skip), None).unwrap();
            let mut next = self.after(&change);
            next.skipped.insert(m(month));
            let stored = Skip {
                id: id(skip),
                month: m(month),
                amount: row.amount,
                source: row.skip,
                counted: false,
                skipped_again: false,
            };
            (next, stored)
        }

        fn undoing(self, skip: &Skip) -> Self {
            let (change, _) = self.undo(skip, m(1)).unwrap();
            let mut next = self.after(&change);
            next.skipped.remove(&skip.month);
            next
        }

        fn rows(&self) -> Vec<(u32, i64)> {
            let number = |month| crate::schedule::months_between(m(1), month) + 1;
            let rows = self.open.iter();
            rows.map(|o| (u32::try_from(number(o.month)).unwrap(), o.amount))
                .collect()
        }
    }

    #[track_caller]
    fn refused<T: std::fmt::Debug>(result: Result<T, AppError>, code: &str) {
        assert_eq!(result.unwrap_err().details[0].code, code);
    }

    #[test]
    fn two_skips_and_the_undo_of_the_first_leave_no_gap() {
        let (s, march) = schedule(&[500; 6]).skipping(3, 1);
        let (s, _june) = s.skipping(6, 2);
        assert_eq!(
            s.rows(),
            [(1, 500), (2, 500), (4, 500), (5, 500), (7, 500), (8, 500)]
        );
        let s = s.undoing(&march);
        assert_eq!(
            s.rows(),
            [(1, 500), (2, 500), (3, 500), (4, 500), (5, 500), (7, 500)]
        );
    }

    #[test]
    fn a_skip_adds_exactly_the_amount_of_its_month() {
        // The last installment is smaller: it stays, and a full month follows it.
        let (s, _) = schedule(&[500, 500, 200]).skipping(1, 1);
        assert_eq!(s.rows(), [(2, 500), (3, 200), (4, 500)]);
        // The smaller last month itself.
        let (s, _) = schedule(&[500, 500, 200]).skipping(3, 1);
        assert_eq!(s.rows(), [(1, 500), (2, 500), (4, 200)]);
    }

    #[test]
    fn an_undo_never_moves_an_installment_into_a_skipped_month() {
        // March adds 7, May adds 8, then 8 is skipped (adds 9): undoing March would move 9 into 8.
        let (s, march) = schedule(&[500; 6]).skipping(3, 1);
        let (s, may) = s.skipping(5, 2);
        let (s, eight) = s.skipping(8, 3);
        refused(s.undo(&march, m(1)), UNDO_LATER_FIRST);
        let again = Skip {
            skipped_again: true,
            ..may
        };
        refused(s.undo(&again, m(1)), UNDO_LATER_FIRST);
        // The later one first: 8 is May's added month again, and then both can go.
        let s = s.undoing(&eight);
        assert_eq!(s.open.last().unwrap().skip, Some(id(2)));
        let s = s.undoing(&march).undoing(&may);
        assert_eq!(s.rows(), schedule(&[500; 6]).rows());
    }

    #[test]
    fn an_undo_has_a_limit_in_time() {
        let (mut s, march) = schedule(&[500; 6]).skipping(3, 1);
        s.runs = vec![run(9, 3, SENT)];
        refused(s.undo(&march, m(1)), MONTH_CLOSED);
        s.runs = vec![run(9, 4, OPEN)];
        refused(s.undo(&march, m(1)), MONTH_PASSED);
        s.runs = vec![run(8, 3, OPEN), run(9, 4, OPEN)];
        assert!(s.undo(&march, m(5)).is_ok());
        s.runs.clear();
        refused(s.undo(&march, m(4)), MONTH_PASSED);
        assert!(s.undo(&march, m(3)).is_ok());
        // A trial run is no later run and closes nothing.
        s.runs = vec![PayRun {
            trial: true,
            ..run(9, 4, OPEN)
        }];
        assert!(s.undo(&march, m(1)).is_ok());
        // The added month is held by a sent run, then gone.
        s.runs = vec![run(8, 3, OPEN), run(9, 7, SENT)];
        s.open.last_mut().unwrap().run = Some(id(9));
        refused(s.undo(&march, m(1)), IN_PAYROLL);
        s.open.pop();
        refused(s.undo(&march, m(1)), UNDO_TOO_LATE);
    }

    #[test]
    fn a_month_that_would_move_into_a_closed_month_refuses_the_undo() {
        let (s, march) = schedule(&[500; 6]).skipping(3, 1);
        let (mut s, _june) = s.skipping(6, 2);
        // Eight would become seven, which the sent run closed.
        s.runs = vec![run(8, 3, OPEN), run(9, 7, SENT)];
        refused(s.undo(&march, m(1)), MONTH_CLOSED);
        s.runs = vec![run(8, 3, OPEN), run(9, 7, OPEN)];
        assert!(s.undo(&march, m(1)).is_ok());
    }

    #[test]
    fn a_new_month_never_falls_into_a_closed_one() {
        let mut s = schedule(&[500; 3]);
        s.runs = vec![run(9, 4, SENT)];
        refused(s.skip(1, id(1), None), MONTH_CLOSED);
        s.runs = vec![run(9, 4, OPEN)];
        assert!(s.skip(1, id(1), None).is_ok());
        refused(s.skip(1, id(1), Some(m(3))), "AFTER_EXIT");
    }

    #[test]
    fn a_held_installment_goes_only_from_an_open_run() {
        let mut s = schedule(&[500; 4]);
        s.open[0].run = Some(id(9));
        s.runs = vec![run(9, 1, SENT)];
        refused(s.skip(1, id(1), None), IN_PAYROLL);
        refused(s.amount(1, 400), IN_PAYROLL);
        // Later free months can change while that run is sent.
        assert!(s.skip(2, id(1), None).is_ok());
        assert!(s.amount(2, 400).is_ok());
        s.runs = vec![run(9, 1, OPEN)];
        assert!(s.skip(1, id(1), None).is_ok());
        // An unknown holder took it just now.
        s.runs.clear();
        refused(s.skip(1, id(1), None), crate::PAYROLL_BUSY);
        // The last installment is the held one: the difference would resize it.
        let mut s = schedule(&[500; 4]);
        s.open[3].run = Some(id(9));
        s.runs = vec![run(9, 4, SENT)];
        refused(s.amount(2, 400), IN_PAYROLL);
        s.runs = vec![run(9, 4, OPEN)];
        assert!(s.amount(2, 400).is_ok());
    }

    #[test]
    fn an_amount_change_touches_one_month_and_the_last() {
        let s = schedule(&[500, 500, 500, 200]);
        let (change, row, last) = s.amount(2, 300).unwrap();
        assert_eq!((row.amount, last), (500, m(4)));
        assert_eq!(
            s.after(&change).rows(),
            [(1, 500), (2, 300), (3, 500), (4, 400)]
        );
        let mut s = schedule(&[500, 500, 500, 200]);
        let (change, ..) = s.amount(1, 699).unwrap();
        assert_eq!(change.write[1].amount, 1);
        refused(s.amount(1, 700), LAST_INSTALLMENT_TOO_SMALL);
        refused(s.amount(1, 1_700), LAST_INSTALLMENT_TOO_SMALL);
        refused(s.amount(1, 1_701), "ABOVE_BALANCE");
        refused(s.amount(1, 0), "ZERO_IS_SKIP");
        refused(s.amount(1, -1), "OUT_OF_RANGE");
        refused(s.amount(1, 500), "NOTHING_CHANGED");
        refused(s.amount(4, 100), LAST_INSTALLMENT);
        refused(s.amount(9, 100), "NOT_OPEN");
        s.gone.insert(9);
        refused(s.amount(9, 100), MONTH_SKIPPED);
    }

    #[test]
    fn an_undo_gives_the_difference_of_the_added_month_to_the_new_last_one() {
        let (s, march) = schedule(&[500; 4]).skipping(3, 1);
        // The added month is the last one and takes 100 of January.
        let (change, ..) = s.amount(1, 400).unwrap();
        let s = s.after(&change);
        assert_eq!(s.rows(), [(1, 400), (2, 500), (4, 500), (5, 600)]);
        assert_eq!(
            s.undoing(&march).rows(),
            [(1, 400), (2, 500), (3, 500), (4, 600)]
        );
        // Only the returned month is left to take it.
        let (s, last) = schedule(&[500; 2]).skipping(2, 1);
        let (change, ..) = s.amount(1, 400).unwrap();
        assert_eq!(s.after(&change).undoing(&last).rows(), [(1, 400), (2, 600)]);
    }

    #[test]
    fn a_new_plan_goes_round_closed_months() {
        let planned = |from: u32| crate::schedule::plan(300, 3, m(from));
        let months = |from: u32, runs: &[PayRun]| -> Vec<NaiveDate> {
            let placed = round_closed_months(planned(from), runs);
            assert_eq!(placed.iter().map(|row| row.amount).sum::<i64>(), 300);
            placed.iter().map(|row| row.due_month).collect()
        };
        assert_eq!(months(3, &[]), [m(3), m(4), m(5)]);
        let runs = [run(8, 3, OPEN), run(9, 4, SENT)];
        assert_eq!(months(3, &runs), [m(3), m(5), m(6)]);
        // March has no run and will not get one: April is the next month that ran.
        assert_eq!(months(3, &runs[1..]), [m(5), m(6), m(7)]);
        let trial = PayRun {
            trial: true,
            ..run(9, 4, SENT)
        };
        assert_eq!(months(3, &[trial]), [m(3), m(4), m(5)]);
        // Two runs of one month pay him: one closed run is enough.
        let two = [run(8, 3, OPEN), run(9, 3, SENT)];
        assert_eq!(first_open_month(&two, m(3)), m(4));
    }

    #[test]
    fn what_a_sent_run_left_for_later_stays_until_it_is_locked() {
        let locked = PayRun {
            sent: false,
            ..run(7, 1, SENT)
        };
        // January is locked and left something over; February was sent and left it again.
        assert!(left_by_a_sent_run(&[locked, run(8, 2, SENT)], m(1)));
        assert!(left_by_a_sent_run(&[locked, run(8, 2, SENT)], m(2)));
        assert!(!left_by_a_sent_run(&[locked, run(8, 2, SENT)], m(3)));
        assert!(!left_by_a_sent_run(&[locked, run(8, 2, OPEN)], m(1)));
        // An open month before a sent one keeps its own installment.
        assert!(!left_by_a_sent_run(
            &[run(7, 1, OPEN), run(8, 2, SENT)],
            m(1)
        ));
    }

    #[test]
    fn a_month_with_an_installment_never_gets_a_second_one() {
        let (mut s, march) = schedule(&[500; 6]).skipping(3, 1);
        s.closed.insert(m(3));
        refused(s.undo(&march, m(1)), MONTH_HAS_INSTALLMENT);
    }
}
