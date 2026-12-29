//! Generated sequences of loan and payroll steps against the database (T-0279 S1): the company and the officer skip
//! months, runs are opened, deleted, made and skipped again, amounts change, installments are recorded as paid outside
//! or early. Three paths to money taken twice were found by hand in the review of #951; this looks for the others.
//!
//! Every seed is one sequence, always the same. A step that is refused (400, 409) is part of the game; any other error
//! fails. After EVERY step the database is compared with a small model of what really happened ([`Loaned`], [`Moved`]):
//! who took how much by which way, which installment each company skip moved, and which months are skipped. A run is also
//! sent back. The installments always sum to the loan, nothing in a sent, approved or locked month moves, `skipped_months`
//! are the skips in force, and `can_undo` is what the undo really answers ([`Game::undoable`]). At the end HR records
//! what is left, the runs go on until the loans are repaid, and the money that was really taken is exactly the loan.
//!
//! `LOAN_SEQUENCES=<first>..<last>` runs other seeds, `--nocapture` prints how often each step was accepted.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use loans::lifecycle::settle;

/// Steps of one sequence before it is brought to its end.
const STEPS: usize = 26;

/// splitmix64: small, seeded, the same everywhere.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap()
    }

    fn of<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        (!from.is_empty()).then(|| &from[self.below(from.len())])
    }
}

/// `YYYY-MM` of the `n`th month from January 2027 (0 = January).
fn month(n: i32) -> String {
    format!("{}-{:02}", 2027 + n / 12, n % 12 + 1)
}

/// An installment as the database has it.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
struct Stored {
    id: Uuid,
    loan_id: Uuid,
    seq: i32,
    month: i32,
    amount: i64,
    status: String,
    payroll_run_id: Option<Uuid>,
}

/// A live run.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
struct Run {
    id: Uuid,
    month: i32,
    status: String,
}

#[derive(Debug, Clone, Default)]
struct State {
    rows: Vec<Stored>,
    /// By month.
    runs: Vec<Run>,
}

impl State {
    fn of(&self, loan: Uuid) -> impl Iterator<Item = &Stored> {
        self.rows.iter().filter(move |row| row.loan_id == loan)
    }

    fn open(&self, loan: Uuid) -> Vec<&Stored> {
        self.of(loan).filter(|r| r.status == "SCHEDULED").collect()
    }

    /// What is due of `loan` by the month of `run` and `run` does not hold.
    fn missed(&self, loan: Uuid, run: &Run) -> i64 {
        let due = self.open(loan).into_iter().filter(|r| r.month <= run.month);
        due.filter(|r| r.payroll_run_id != Some(run.id))
            .map(|r| r.amount)
            .sum()
    }

    /// The months of `loan` with an installment, deducted and settled ones too. `payments` are no installments of a month.
    fn standing(&self, loan: Uuid, payments: &BTreeSet<Uuid>) -> Vec<i32> {
        let stands = self.of(loan).filter(|r| r.status != "CANCELLED");
        let stands = stands.filter(|r| !payments.contains(&r.id));
        stands.map(|r| r.month).collect()
    }

    /// How many installments stand in a month that has one already.
    fn doubled(&self, loan: Uuid, payments: &BTreeSet<Uuid>) -> usize {
        let months = self.standing(loan, payments);
        let different: BTreeSet<i32> = months.iter().copied().collect();
        months.len() - different.len()
    }
}

/// What the model knows of one loan.
#[derive(Debug)]
struct Loaned {
    id: Uuid,
    employee: Uuid,
    principal: i64,
    deducted: i64,
    /// Recorded on a skipped run as paid outside.
    outside: i64,
    /// Recorded on the loan as an early payment.
    early: i64,
    /// Really given by the employee, however it was recorded: outside this system or in cash.
    given: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    /// Still to be deducted, as this `seq`.
    Waits(i32),
    /// Deducted, or settled by an early payment.
    Closed,
    /// A new plan replaced it.
    Replanned,
    Recorded,
}

/// An installment a company skip moved.
#[derive(Debug)]
struct Moved {
    loan: Uuid,
    /// The run that skipped the month.
    run: Uuid,
    month: i32,
    /// Its id when it was moved: what the run lists.
    item: Uuid,
    amount: i64,
    /// The loan's skip of it.
    skip: Option<Uuid>,
    now: Now,
    /// The employee paid it outside this system.
    given: bool,
    /// The run lists it for HR while the month is skipped.
    listed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    OfficerSkip,
    Undo,
    Amount,
    Early,
    Reschedule,
    Create,
    CompanySkip,
    Open,
    Delete,
    Calculate,
    Send,
    Return,
    Lock,
    Record,
}

/// What an accepted step did to the schedule, as far as the model must know it to follow an installment.
#[derive(Debug, Clone, Copy)]
enum Did {
    Nothing,
    Skipped,
    Changed,
    Undone { month: i32, added: i32 },
    Replanned,
}

struct Game {
    w: World,
    dice: Dice,
    loans: Vec<Loaned>,
    moved: Vec<Moved>,
    log: Vec<String>,
    tally: BTreeMap<Step, (usize, usize)>,
    /// Runs that skipped, were opened and skipped again.
    skipped_again: usize,
    refunded: i64,
    /// Taken outside and on no list any more: a new plan and a deleted run (T-0116, l951-6), or settled on the loan
    /// before the month was skipped again.
    unlisted: (usize, usize),
    /// The rows an early payment wrote beside the new plan: money, no installment of the month they stand in.
    payments: BTreeSet<Uuid>,
    /// (loan, month) of every skip that was not undone.
    skips: Vec<(Uuid, i32)>,
    /// The skips whose month is locked and whose undo was refused since.
    locked: BTreeSet<Uuid>,
    /// `can_undo` true and false, as compared with the undo.
    undoable: (usize, usize),
}

/// While `active`, an undo runs to its end and its commit fails: whether it would be saved, with nothing saved.
const DRY_RUN: &str = "\
    CREATE TABLE test_dry_run (active boolean NOT NULL); \
    INSERT INTO test_dry_run VALUES (false); \
    GRANT SELECT ON test_dry_run TO app_user; \
    CREATE FUNCTION test_dry_run() RETURNS trigger LANGUAGE plpgsql AS \
      $f$ BEGIN IF (SELECT active FROM public.test_dry_run) THEN RAISE EXCEPTION 'dry run' USING ERRCODE = 'ZZ001'; END IF; \
      RETURN NULL; END $f$; \
    CREATE CONSTRAINT TRIGGER test_dry_run AFTER INSERT ON loan_events DEFERRABLE INITIALLY DEFERRED \
      FOR EACH ROW WHEN (NEW.kind = 'SKIP_UNDONE') EXECUTE FUNCTION test_dry_run()";

type Checked<T = ()> = Result<T, String>;

/// An error a user may get; anything else is a failure of the test.
fn refusal(error: &AppError) -> Checked<String> {
    match error.code {
        ErrorCode::Conflict | ErrorCode::ValidationFailed => {
            let detail = error.details.first();
            Ok(detail.map_or_else(|| error.message.to_string(), |d| d.code.to_string()))
        }
        _ => Err(format!("not a refusal: {error:?}")),
    }
}

macro_rules! ensure {
    ($ok:expr, $($text:tt)*) => {
        if !$ok {
            return Err(format!($($text)*));
        }
    };
}

impl Game {
    async fn new(seed: u64) -> Self {
        let w = world().await;
        sqlx::raw_sql(DRY_RUN)
            .execute(w.db.migrator())
            .await
            .unwrap();
        let mut dice = Dice(seed);
        let mut loans = Vec::new();
        let mut add = |loan: &Loan, employee| {
            loans.push(Loaned {
                id: loan.id,
                employee,
                principal: loan.principal.halalas(),
                deducted: 0,
                outside: 0,
                early: 0,
                given: 0,
            });
        };
        let count = 2 + i32::try_from(dice.below(3)).unwrap();
        add(&loan(&w, count, "2027-01").await, w.senior);
        if seed.is_multiple_of(2) {
            add(&paid(&w, 90_000, 3, "2027-02").await, w.senior);
        }
        if seed.is_multiple_of(3) {
            let id = other_loan(&w).await;
            add(&loan_of(&w, id).await, w.junior);
        }
        Game {
            w,
            dice,
            loans,
            moved: Vec::new(),
            log: Vec::new(),
            tally: BTreeMap::new(),
            skipped_again: 0,
            refunded: 0,
            unlisted: (0, 0),
            payments: BTreeSet::new(),
            skips: Vec::new(),
            locked: BTreeSet::new(),
            undoable: (0, 0),
        }
    }

    async fn state(&self) -> State {
        const ROWS: &str = "SELECT id, loan_id, seq, amount, status, payroll_run_id, \
            ((extract(year FROM due_month) - 2027) * 12 + extract(month FROM due_month) - 1)::int AS month \
            FROM loan_installments ORDER BY loan_id, due_month, seq";
        const RUNS: &str = "SELECT id, status, \
            ((extract(year FROM period_start) - 2027) * 12 + extract(month FROM period_start) - 1)::int AS month \
            FROM payroll_runs ORDER BY period_start";
        let mut tx = self
            .w
            .db
            .app_user()
            .begin_tenant(&self.w.tenant)
            .await
            .unwrap();
        let rows = sqlx::query_as(ROWS).fetch_all(&mut *tx).await.unwrap();
        let runs = sqlx::query_as(RUNS).fetch_all(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        State { rows, runs }
    }

    /// Nobody changes his own loan: the owner acts on the one of the payroll officer.
    fn by(&self, loan: Uuid) -> Principal {
        let own = self
            .loans
            .iter()
            .any(|l| l.id == loan && l.employee == self.w.junior);
        if own { self.w.owner } else { self.w.hr }
    }

    async fn read(&self, loan: Uuid) -> Loan {
        loan_of(&self.w, loan).await
    }

    fn loaned(&mut self, loan: Uuid) -> &mut Loaned {
        self.loans.iter_mut().find(|l| l.id == loan).unwrap()
    }

    /// The next step, by what the last run allows; None = nothing sensible for it.
    fn choose(&mut self, state: &State) -> Step {
        use Step::*;
        let mut likely: Vec<(Step, usize)> = vec![
            (OfficerSkip, 4),
            (Undo, 5),
            (Amount, 3),
            (Early, 2),
            (Reschedule, 2),
            (
                Record,
                if self.to_record(state).is_empty() {
                    0
                } else {
                    5
                },
            ),
        ];
        let last = state.runs.last().map(|run| run.status.as_str());
        likely.extend(match last {
            Some("DRAFT" | "CALCULATED") => {
                vec![
                    (CompanySkip, 22),
                    (Delete, 5),
                    (Lock, 4),
                    (Calculate, 3),
                    (Send, 9),
                ]
            }
            Some("SKIPPED") => vec![(Open, 14), (Create, 9)],
            // Mostly a new plan: it must go round the month that was sent.
            Some("REVIEWED") => vec![(Lock, 7), (Return, 9), (Reschedule, 7), (Early, 5)],
            _ => vec![(Create, 20)],
        });
        let sum = likely.iter().map(|(_, weight)| weight).sum();
        let mut at = self.dice.below(sum);
        for (step, weight) in likely {
            if at < weight {
                return step;
            }
            at -= weight;
        }
        unreachable!()
    }

    /// What HR can record now: taken outside, and listed on a skipped run.
    fn to_record(&self, state: &State) -> Vec<usize> {
        let runs = state.runs.iter();
        let skipped: Vec<Uuid> = runs
            .filter(|r| r.status == "SKIPPED")
            .map(|r| r.id)
            .collect();
        let all = self.moved.iter().enumerate();
        all.filter(|(_, m)| {
            m.given && m.now != Now::Recorded && m.listed && skipped.contains(&m.run)
        })
        .map(|(n, _)| n)
        .collect()
    }

    /// Runs one step and compares everything afterwards.
    async fn turn(&mut self, step: Step) -> Checked {
        let before = self.state().await;
        let pick = self.dice.below(self.loans.len());
        let loan = self.loans[pick].id;
        let doubled: Vec<usize> = {
            let loans = self.loans.iter();
            loans
                .map(|l| before.doubled(l.id, &self.payments))
                .collect()
        };
        self.log.push(format!("{step:?}"));
        let did = self.play(step, &before, loan).await?;
        let counts = self.tally.entry(step).or_default();
        counts.0 += 1;
        counts.1 += usize::from(did.is_some());
        let line = self.log.last_mut().unwrap();
        line.push_str(if did.is_some() { ": done" } else { ": refused" });
        let after = self.state().await;
        self.find_payments(&before, &after);
        self.follow(loan, did, &before, &after)?;
        for (l, doubled) in self.loans.iter().zip(doubled) {
            // A new plan does not know skipped or held months (T-0116, l951-2); no other step doubles a month.
            let planned = l.id == loan && matches!(did, Some(Did::Replanned));
            ensure!(
                planned || after.doubled(l.id, &self.payments) <= doubled,
                "a month got two installments"
            );
            for run in before.runs.iter().filter(|r| r.status == "REVIEWED") {
                ensure!(
                    after.missed(l.id, run) <= before.missed(l.id, run),
                    "an installment came into {}, which was sent",
                    month(run.month)
                );
            }
        }
        self.unmoved(&before, &after)?;
        self.balanced(&after).await?;
        self.skipped(&after).await?;
        self.listed(&after).await
    }

    /// A row that is SETTLED when it is written is an early payment.
    fn find_payments(&mut self, before: &State, after: &State) {
        let known: BTreeSet<Uuid> = before.rows.iter().map(|r| r.id).collect();
        let new = after.rows.iter().filter(|r| !known.contains(&r.id));
        let paid = new.filter(|r| r.status == "SETTLED").map(|r| r.id);
        self.payments.extend(paid);
    }

    fn note(&mut self, text: String) {
        self.log.last_mut().unwrap().push_str(&text);
    }

    /// Some = accepted.
    async fn play(&mut self, step: Step, before: &State, loan: Uuid) -> Checked<Option<Did>> {
        let run = before.runs.last().cloned();
        match step {
            Step::OfficerSkip | Step::Amount | Step::Undo | Step::Reschedule | Step::Early => {
                self.on_the_loan(step, before, loan).await
            }
            Step::Create => {
                let next = run.map_or(0, |run| run.month + 1);
                self.note(format!(" {}", month(next)));
                let input = PayrollRunInput {
                    legal_entity_id: self.w.entity,
                    month: month(next),
                };
                let w = &self.w;
                let made = payroll::runs::create(&w.payroll, &caller(&w.hr), &meta(), &input).await;
                accepted(made)
            }
            Step::CompanySkip => self.company_skips(before, &run.unwrap()).await,
            Step::Open => {
                let run = run.unwrap();
                let w = &self.w;
                let opened =
                    payroll::month_order::unskip(&w.payroll, &caller(&w.hr), &meta(), run.id).await;
                accepted(opened)
            }
            Step::Delete => {
                let run = run.unwrap();
                let w = &self.w;
                let gone =
                    payroll::run_delete::delete(&w.payroll, &caller(&w.hr), &meta(), run.id).await;
                let gone = accepted(gone)?;
                if gone.is_some() {
                    for moved in self.moved.iter_mut().filter(|m| m.run == run.id) {
                        moved.listed = false;
                    }
                }
                Ok(gone)
            }
            Step::Calculate => {
                let w = &self.w;
                let hr = caller(&w.hr);
                let run = run.unwrap().id;
                accepted(payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run).await)
            }
            Step::Send => self.send(&run.unwrap()).await,
            Step::Return => self.send_back(run.unwrap().id).await,
            Step::Lock => self.lock(&run.unwrap()).await,
            Step::Record => {
                let which = self.to_record(before);
                match self.dice.of(&which).copied() {
                    Some(n) => Ok(self.record(n).await?.is_none().then_some(Did::Nothing)),
                    None => Ok(None),
                }
            }
        }
    }

    async fn on_the_loan(&mut self, step: Step, before: &State, id: Uuid) -> Checked<Option<Did>> {
        let loan = self.read(id).await;
        let by = self.by(id);
        let mut open: Vec<Stored> = before.open(id).into_iter().cloned().collect();
        if step == Step::Amount && open.len() > 1 {
            // The last one takes the difference and is refused itself.
            open.pop();
        }
        let Some(row) = self.dice.of(&open).cloned() else {
            return Ok(None);
        };
        self.note(format!(" loan {} {}", self.name(id), month(row.month)));
        let version = loan.schedule_version;
        let (by, m) = (caller(&by), meta());
        match step {
            Step::OfficerSkip => {
                let input = SkipLoanMonthInput {
                    installment_seq: row.seq,
                    reason: None,
                    schedule_version: version,
                };
                let done = skip_month(&self.w.loans, &by, &m, id, &input).await;
                if accepted(done)?.is_none() {
                    return Ok(None);
                }
                self.skips.push((id, row.month));
                Ok(Some(Did::Skipped))
            }
            Step::Amount => {
                let halalas = [10_000, 25_000, 45_000, 60_000][self.dice.below(4)];
                self.note(format!(" -> {}", halalas / 100));
                let input = ChangeLoanMonthAmountInput {
                    installment_seq: row.seq,
                    amount: Money::from_halalas(halalas),
                    reason: None,
                    schedule_version: version,
                };
                let done = change_amount(&self.w.loans, &by, &m, id, &input).await;
                Ok(accepted(done)?.map(|_| Did::Changed))
            }
            Step::Undo => {
                // Mostly a month that is not over yet: the others are refused.
                let now = before.runs.last().map_or(0, |run| run.month);
                let mut skips = loan.skipped_months.clone();
                if self.dice.below(5) > 0 {
                    skips.retain(|s| number_of(&s.month) >= now);
                }
                let Some(skip) = self.dice.of(&skips).cloned() else {
                    return Ok(None);
                };
                self.note(format!(" skip of {}", skip.month));
                let added = loan.installments.iter().find(|i| {
                    i.status == InstallmentStatus::Scheduled && i.added_by_skip_id == Some(skip.id)
                });
                let added = added.map(|i| i.seq);
                let input = UndoLoanSkipInput {
                    reason: None,
                    schedule_version: version,
                };
                let done = undo_skip(&self.w.loans, &by, &m, id, skip.id, &input).await;
                if accepted(done)?.is_none() {
                    return Ok(None);
                }
                self.unskipped(id, number_of(&skip.month))?;
                // What the company moved is back in its month: it was not taken outside after all.
                let mut back = 0;
                self.moved.retain(|moved| {
                    let stays = moved.skip != Some(skip.id);
                    back += if moved.given && !stays {
                        moved.amount
                    } else {
                        0
                    };
                    stays
                });
                self.loaned(id).given -= back;
                Ok(Some(Did::Undone {
                    month: number_of(&skip.month),
                    added: added.ok_or("undone without an added month")?,
                }))
            }
            Step::Reschedule => {
                let last = before.runs.last();
                let sent = last.filter(|r| r.status == "REVIEWED").map(|r| r.month);
                let from = match sent {
                    Some(sent) if self.dice.below(2) == 0 => sent,
                    _ => open.iter().map(|r| r.month).min().unwrap() + self.dice.below(2) as i32,
                };
                self.note(format!(" from {}", month(from)));
                let input = RescheduleInput {
                    from_month: month(from),
                    installment_count: Some(2 + self.dice.below(2) as i32),
                    monthly_amount: None,
                    reason: "Synthetic reason".to_owned(),
                    schedule_version: version,
                };
                let done = loans::lifecycle::reschedule(&self.w.loans, &by, &m, id, &input).await;
                let done = accepted(done)?;
                ensure!(
                    done.is_none() || Some(from) != sent,
                    "a new plan starts in {}, which was sent",
                    month(from)
                );
                Ok(done.map(|_| Did::Replanned))
            }
            _ => {
                let amount = [row.amount, 70_000, 45_000][self.dice.below(3)];
                let smaller = self.dice.below(3) == 0;
                let effect = smaller.then_some(SettleEffect::SmallerInstallments);
                match self.pay_early(id, amount, effect).await? {
                    None => {
                        self.loaned(id).given += amount;
                        Ok(Some(Did::Replanned))
                    }
                    Some(_) => Ok(None),
                }
            }
        }
    }

    fn name(&self, loan: Uuid) -> usize {
        self.loans.iter().position(|l| l.id == loan).unwrap() + 1
    }

    /// The refusal, or None when it is recorded.
    async fn pay_early(
        &mut self,
        id: Uuid,
        amount: i64,
        effect: Option<SettleEffect>,
    ) -> Checked<Option<String>> {
        self.note(format!(" early {} {effect:?}", amount as f64 / 100.0));
        let loan = self.read(id).await;
        let paid = SettleInput {
            effect,
            ..payment(&loan, amount, None)
        };
        let by = self.by(id);
        match settle(&self.w.loans, &caller(&by), &meta(), id, Some(&paid)).await {
            Ok(_) => {
                self.loaned(id).early += amount;
                Ok(None)
            }
            Err(error) => refusal(&error).map(Some),
        }
    }

    async fn company_skips(&mut self, before: &State, run: &Run) -> Checked<Option<Did>> {
        self.note(format!(" {}", month(run.month)));
        let input = PayrollRunSkipInput {
            reason: "Paid by the system beside this one.".to_owned(),
            wages_paid_outside: true,
        };
        let w = &self.w;
        let done =
            payroll::month_order::skip(&w.payroll, &caller(&w.hr), &meta(), run.id, &input).await;
        if accepted(done)?.is_none() {
            return Ok(None);
        }
        if self.moved.iter().any(|m| m.run == run.id) {
            self.skipped_again += 1;
        }
        for moved in self.moved.iter_mut().filter(|m| m.run == run.id) {
            moved.listed = matches!(moved.now, Now::Waits(_) | Now::Replanned);
        }
        // What was due in the month moves; most of it was taken by the other system, the rest nobody took.
        for row in before
            .rows
            .iter()
            .filter(|r| r.status == "SCHEDULED" && r.month == run.month)
        {
            self.skips.push((row.loan_id, row.month));
            let loan = self.read(row.loan_id).await;
            let skips = loan
                .skipped_months
                .iter()
                .filter(|s| s.month == month(run.month));
            let waits = Now::Waits(row.seq);
            let given_before = self
                .moved
                .iter()
                .any(|m| m.loan == row.loan_id && m.now == waits && m.given);
            let given = !given_before && self.dice.below(4) > 0;
            if given {
                self.loaned(row.loan_id).given += row.amount;
            }
            let text = if given { "taken outside" } else { "not taken" };
            self.note(format!(
                " (loan {}: {} {text})",
                self.name(row.loan_id),
                row.amount / 100
            ));
            self.moved.push(Moved {
                loan: row.loan_id,
                run: run.id,
                month: run.month,
                item: row.id,
                amount: row.amount,
                skip: skips.map(|s| s.id).next(),
                now: waits,
                given,
                listed: true,
            });
        }
        Ok(Some(Did::Nothing))
    }

    async fn send(&mut self, run: &Run) -> Checked<Option<Did>> {
        let w = &self.w;
        let hr = caller(&w.hr);
        let calculated = payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id).await;
        if accepted(calculated)?.is_none() {
            return Ok(None);
        }
        accepted(payroll::runs::review(&w.payroll, &hr, &meta(), run.id).await)
    }

    /// The approver sends the run back: it is open again.
    async fn send_back(&self, run: Uuid) -> Checked<Option<Did>> {
        let w = &self.w;
        let engine = &w.payroll.attendance.approvals;
        let sent = payroll::runs::get(&w.payroll, &caller(&w.hr), run).await;
        let request = sent.unwrap().approval_request_id.unwrap();
        let owner = caller(&w.owner);
        let detail = approvals::requests::get(engine, &owner, request).await;
        let input = DecisionInput {
            decision: Decision::Reject,
            activation: detail.unwrap().request.activation,
            comment: Some("Synthetic comment".to_owned()),
        };
        let decided = approvals::requests::decide(engine, &owner, &meta(), request, &input).await;
        decided.map_err(|error| format!("not sent back: {error:?}"))?;
        drain(w).await;
        ensure!(
            run_status(w, run).await == RunStatus::Calculated,
            "the run did not come back"
        );
        Ok(Some(Did::Nothing))
    }

    /// One skip of `month` was undone.
    fn unskipped(&mut self, loan: Uuid, month: i32) -> Checked {
        let mut skips = self.skips.iter();
        let at = skips.position(|skip| *skip == (loan, month));
        self.skips
            .swap_remove(at.ok_or("undone and never skipped")?);
        Ok(())
    }

    /// Everyone approves the sent run and HR locks it; the refusal, or None when it is locked.
    async fn approve_and_lock(&self, run: Uuid) -> Checked<Option<String>> {
        let w = &self.w;
        let hr = caller(&w.hr);
        let sent = payroll::runs::get(&w.payroll, &hr, run).await.unwrap();
        let request = sent.approval_request_id.unwrap();
        decide_all(&w.payroll.attendance.approvals, w, request, &[&w.owner]).await;
        drain(w).await;
        match payroll::runs::lock(&w.payroll, &hr, &meta(), run).await {
            Ok(_) => Ok(None),
            Err(error) => refusal(&error).map(Some),
        }
    }

    /// Calculated, sent, approved and locked: the model says what it must deduct before it does.
    async fn lock(&mut self, run: &Run) -> Checked<Option<Did>> {
        self.note(format!(" {}", month(run.month)));
        if run.status != "REVIEWED" && self.send(run).await?.is_none() {
            return Ok(None);
        }
        let state = self.state().await;
        // Whatever happened to the loans since it was sent, nothing of it is in this month (T-0116, l951-1).
        let refused = self.approve_and_lock(run.id).await?;
        ensure!(
            refused.is_none(),
            "an approved run was not locked: {refused:?}"
        );
        let mut lines: BTreeMap<Uuid, i64> = BTreeMap::new();
        for loan in &mut self.loans {
            let due = state
                .rows
                .iter()
                .filter(|r| r.loan_id == loan.id && r.status == "SCHEDULED");
            let due: i64 = due.filter(|r| r.month <= run.month).map(|r| r.amount).sum();
            loan.deducted += due;
            *lines.entry(loan.employee).or_default() += due;
        }
        for (employee, due) in lines {
            let taken = loan_lines(&self.w, run.id, employee).await;
            ensure!(
                taken == due,
                "{} takes {taken}, not {due}",
                month(run.month)
            );
        }
        // The month was opened and ran here after all, so nothing was taken outside for it.
        for n in 0..self.moved.len() {
            if self.moved[n].run == run.id
                && self.moved[n].given
                && self.moved[n].now != Now::Recorded
            {
                let (loan, amount) = (self.moved[n].loan, self.moved[n].amount);
                self.loaned(loan).given -= amount;
            }
        }
        self.moved
            .retain(|m| m.run != run.id || m.now == Now::Recorded);
        Ok(Some(Did::Nothing))
    }

    /// HR records moved installment `n` as paid outside; the refusal, or None when it is recorded.
    async fn record(&mut self, n: usize) -> Checked<Option<String>> {
        let (run, item, loan, amount) = {
            let m = &self.moved[n];
            (m.run, m.item, m.loan, m.amount)
        };
        self.note(format!(
            " loan {} {}",
            self.name(loan),
            month(self.moved[n].month)
        ));
        let list = self.items(run).await;
        let found = list
            .iter()
            .find(|i| i.item_id == item)
            .ok_or("the item is not listed")?;
        let input = PayrollSkipItemCloseInput {
            outcome: PayrollSkipItemOutcome::SettledOutside,
            reason: "Taken by the system beside this one.".to_owned(),
        };
        let w = &self.w;
        let id = found.id.unwrap();
        let hr = caller(&w.hr);
        match payroll::skip_items::close(&w.payroll, &hr, &meta(), run, id, &input).await {
            Ok(_) => {
                ensure!(
                    found.amount.halalas() == amount,
                    "another amount was listed"
                );
                self.loaned(loan).outside += amount;
                self.moved[n].now = Now::Recorded;
                self.moved[n].listed = false;
                Ok(None)
            }
            Err(error) => {
                let code = refusal(&error)?;
                self.note(format!(" {code}"));
                Ok(Some(code))
            }
        }
    }

    async fn items(&self, run: Uuid) -> Vec<payroll::skip_items::PayrollSkipItem> {
        let w = &self.w;
        let list = payroll::skip_items::preview(&w.payroll, &caller(&w.hr), run).await;
        let items = list.unwrap().items.into_iter();
        items
            .filter(|i| i.kind == PayrollSkipItemKind::LoanInstallment)
            .collect()
    }

    /// Where the moved installments are now, from the rows before and after: by month and number, never by the links the
    /// server uses.
    fn follow(
        &mut self,
        changed: Uuid,
        did: Option<Did>,
        before: &State,
        after: &State,
    ) -> Checked {
        for moved in &mut self.moved {
            let Now::Waits(seq) = moved.now else { continue };
            let row = |state: &State| state.of(moved.loan).find(|r| r.seq == seq).cloned();
            let now = row(after).ok_or("an installment vanished")?;
            moved.now = match now.status.as_str() {
                "SCHEDULED" => continue,
                "DEDUCTED" | "SETTLED" => Now::Closed,
                _ => {
                    ensure!(moved.loan == changed, "another loan's installment changed");
                    let was = row(before).ok_or("an installment came from nowhere")?.month;
                    let to = match did {
                        Some(Did::Replanned) => None,
                        Some(Did::Changed) => Some(was),
                        Some(Did::Undone { month, added }) if seq == added => Some(month),
                        Some(Did::Undone { added, .. }) => {
                            let gone = before.of(changed).find(|r| r.seq == added);
                            let gone = gone.ok_or("no added month")?.month;
                            Some(if was > gone { was - 1 } else { was })
                        }
                        Some(Did::Skipped) => after.open(changed).last().map(|r| r.month),
                        _ => return Err("an installment was cancelled by nothing".to_owned()),
                    };
                    match to {
                        None => Now::Replanned,
                        Some(to) => {
                            let new = after.open(changed).into_iter().find(|r| r.month == to);
                            Now::Waits(new.ok_or("an installment was lost")?.seq)
                        }
                    }
                }
            };
        }
        Ok(())
    }

    /// Nothing a sent or locked run holds, nothing that is closed and nothing in the month of such a run moves or changes,
    /// and nothing comes into it.
    fn unmoved(&self, before: &State, after: &State) -> Checked {
        let sent = |run: &&Run| matches!(run.status.as_str(), "REVIEWED" | "APPROVED" | "LOCKED");
        for run in before.runs.iter().filter(sent) {
            let back = after.runs.iter().any(|r| r.id == run.id && !sent(&r));
            let stands = |state: &State| -> Vec<(Uuid, i64)> {
                let rows = state.rows.iter();
                let here = rows.filter(|r| r.month == run.month && r.status != "CANCELLED");
                let mut here: Vec<_> = here.map(|r| (r.id, r.amount)).collect();
                here.sort_unstable();
                here
            };
            ensure!(
                back || stands(before) == stands(after),
                "{} is closed and its installments changed",
                month(run.month)
            );
        }
        let closed: BTreeSet<Uuid> = before
            .runs
            .iter()
            .filter(|r| !matches!(r.status.as_str(), "DRAFT" | "CALCULATED" | "SKIPPED"))
            .map(|r| r.id)
            .collect();
        for row in &before.rows {
            let held = row.payroll_run_id.is_some_and(|run| closed.contains(&run));
            if row.status == "CANCELLED" || (row.status == "SCHEDULED" && !held) {
                continue;
            }
            let now = after
                .rows
                .iter()
                .find(|r| r.id == row.id)
                .ok_or("a row vanished")?;
            let same = (now.month, now.amount, now.payroll_run_id)
                == (row.month, row.amount, row.payroll_run_id);
            let status = now.status == row.status || (held && now.status == "DEDUCTED");
            ensure!(
                same && status,
                "a held or closed installment moved: {row:?} -> {now:?}"
            );
        }
        Ok(())
    }

    /// `skipped_months` of every loan are the skips in force: taken back by nobody, no installment in the month, one after
    /// it. And `can_undo` is what the undo answers to the same person: each one is tried, up to its commit.
    async fn skipped(&mut self, state: &State) -> Checked {
        let ids: Vec<Uuid> = self.loans.iter().map(|l| l.id).collect();
        for id in ids {
            let who = self.by(id);
            let standing = state.standing(id, &self.payments);
            let mine = self.skips.iter().filter(|(loan, _)| *loan == id);
            let in_force: BTreeSet<i32> = mine
                .map(|(_, month)| *month)
                .filter(|month| !standing.contains(month) && standing.iter().any(|m| m > month))
                .collect();
            let loan = loans::loans::get(&self.w.loans, &caller(&who), id).await;
            let loan = loan.unwrap();
            let shown: Vec<i32> = loan
                .skipped_months
                .iter()
                .map(|s| number_of(&s.month))
                .collect();
            ensure!(
                shown == in_force.iter().copied().collect::<Vec<_>>(),
                "loan {} shows the skipped months {shown:?}, not {in_force:?}",
                self.name(id)
            );
            for skip in &loan.skipped_months {
                // Tried once after the run of its month is locked: that stays.
                let month = number_of(&skip.month);
                let mut runs = state.runs.iter();
                let locked = runs.any(|r| r.month == month && r.status == "LOCKED");
                if locked && !skip.can_undo && !self.locked.insert(skip.id) {
                    continue;
                }
                let answer = self.would_undo(&who, &loan, skip.id).await?;
                ensure!(
                    skip.can_undo == answer.is_none(),
                    "loan {}, skip of {}: can_undo is {}, and the undo answers {}",
                    self.name(id),
                    skip.month,
                    skip.can_undo,
                    answer.as_deref().unwrap_or("yes")
                );
                // An early payment is no installment of its month (T-0116, qa29-1). Only one that HR recorded as paid
                // outside is: the months after it cannot move into it.
                let mut settled = state.of(id).filter(|r| r.status == "SETTLED");
                let recorded = settled.any(|r| !self.payments.contains(&r.id));
                ensure!(
                    recorded || answer.as_deref() != Some("MONTH_HAS_INSTALLMENT"),
                    "loan {}, skip of {}: the undo finds an installment where none stands",
                    self.name(id),
                    skip.month
                );
                self.undoable.0 += usize::from(skip.can_undo);
                self.undoable.1 += usize::from(!skip.can_undo);
            }
        }
        Ok(())
    }

    /// The refusal of the undo, or None when it would be saved. Nothing is.
    async fn would_undo(
        &self,
        who: &Principal,
        loan: &Loan,
        skip: Uuid,
    ) -> Checked<Option<String>> {
        let switch = async |active: bool| {
            sqlx::query("UPDATE test_dry_run SET active = $1")
                .bind(active)
                .execute(self.w.db.migrator())
                .await
                .unwrap();
        };
        let input = UndoLoanSkipInput {
            reason: None,
            schedule_version: loan.schedule_version,
        };
        switch(true).await;
        let tried = undo_skip(&self.w.loans, &caller(who), &meta(), loan.id, skip, &input).await;
        switch(false).await;
        match tried {
            Ok(_) => Err("the dry run was saved".to_owned()),
            Err(error) if error.is_server_error() => Ok(None),
            Err(error) => refusal(&error).map(Some),
        }
    }

    /// The installments, the balance and the model say the same.
    async fn balanced(&self, state: &State) -> Checked {
        for l in &self.loans {
            let loan = self.read(l.id).await;
            let left = loan.outstanding.halalas();
            let open: i64 = state.open(l.id).iter().map(|r| r.amount).sum();
            ensure!(open == left, "open installments {open}, balance {left}");
            let stands = state.of(l.id).filter(|r| r.status != "CANCELLED");
            let sum: i64 = stands.map(|r| r.amount).sum();
            ensure!(
                sum == l.principal,
                "the installments sum to {sum}, not {}",
                l.principal
            );
            let taken = l.deducted + l.outside + l.early;
            ensure!(
                taken + left == l.principal,
                "loan {}: taken {taken} (deducted {}, outside {}, early {}) and {left} left of {}",
                self.name(l.id),
                l.deducted,
                l.outside,
                l.early,
                l.principal
            );
        }
        Ok(())
    }

    /// Every skipped run lists for HR what it moved, once, with the amount of the month, and nothing else. Not listed any
    /// more after the month was opened and skipped again: what was deducted, settled or recorded meanwhile. The one
    /// exception is an installment that a new plan replaced and whose run was then deleted (T-0116, l951-6); [`Moved::listed`]
    /// is false for it, and every other check still holds.
    async fn listed(&self, state: &State) -> Checked {
        for moved in self.moved.iter().filter(|m| matches!(m.now, Now::Waits(_))) {
            let run = state.runs.iter().find(|r| r.id == moved.run);
            let kept = run.is_some() && moved.listed;
            ensure!(
                kept,
                "nothing lists the installment moved from {}",
                month(moved.month)
            );
        }
        for run in state.runs.iter().filter(|r| r.status == "SKIPPED") {
            let items = self.items(run.id).await;
            let mut open: Vec<(Uuid, i64)> = items
                .iter()
                .filter(|i| i.outcome.is_none())
                .map(|i| (i.item_id, i.amount.halalas()))
                .collect();
            open.sort_unstable();
            let mine = self.moved.iter().filter(|m| m.run == run.id && m.listed);
            let mut wanted: Vec<(Uuid, i64)> = mine.map(|m| (m.item, m.amount)).collect();
            wanted.sort_unstable();
            ensure!(
                open == wanted,
                "{} lists {open:?}, not {wanted:?}",
                month(run.month)
            );
        }
        Ok(())
    }

    /// The end: HR records everything that was taken outside, following what the refusals say, and the runs go on until
    /// the loans are repaid. What was really taken is then exactly the loan.
    async fn finish(&mut self) -> Checked {
        let state = self.state().await;
        if let Some(run) = state.runs.last().filter(|r| r.status != "SKIPPED") {
            let step = if self.moved.iter().any(|m| m.run == run.id) && run.status != "REVIEWED" {
                Step::CompanySkip
            } else {
                Step::Lock
            };
            if run.status != "LOCKED" {
                self.turn(step).await?;
            }
        }
        // A month that was sent once and came back is not skipped any more: it runs.
        let state = self.state().await;
        let last = state.runs.last().map(|run| run.status.as_str());
        if matches!(last, Some("DRAFT" | "CALCULATED")) {
            self.turn(Step::Lock).await?;
        }
        for n in 0..self.moved.len() {
            if !self.moved[n].given || self.moved[n].now == Now::Recorded {
                continue;
            }
            self.log.push("Finish: record".to_owned());
            if self.moved[n].listed {
                match self.record(n).await?.as_deref() {
                    None => continue,
                    // The texts of these send HR to the loan: an early payment of the amount.
                    Some(
                        "INSTALLMENT_CHANGED"
                        | "INSTALLMENT_SETTLED"
                        | "INSTALLMENT_DEDUCTED"
                        | "LOAN_REPLANNED",
                    ) => {}
                    // This one says that it is deducted or closed already, so HR does nothing.
                    Some(_) => continue,
                }
            }
            // Not listed: settled or replanned meanwhile, on the loan itself. HR records it there.
            if !self.moved[n].listed {
                match self.moved[n].now {
                    Now::Replanned => self.unlisted.0 += 1,
                    _ => self.unlisted.1 += 1,
                }
            }
            let before = self.state().await;
            let (loan, amount) = (self.moved[n].loan, self.moved[n].amount);
            let left = self.read(loan).await.outstanding.halalas();
            let paid = amount.min(left);
            if paid > 0
                && let Some(code) = self.pay_early(loan, paid, None).await?
            {
                return Err(format!(
                    "the next step of the refusal does not work: {code}"
                ));
            }
            // More was taken than was left: the employee gets it back, as the text says.
            self.loaned(loan).given -= amount - paid;
            self.refunded += amount - paid;
            let after = self.state().await;
            // Its item stays in the list, as it cannot be closed any more.
            self.moved[n].given = false;
            self.find_payments(&before, &after);
            self.follow(loan, Some(Did::Replanned), &before, &after)?;
            self.balanced(&after).await?;
            self.skipped(&after).await?;
        }
        for _ in 0..60 {
            let mut left = 0;
            for l in &self.loans {
                left += self.read(l.id).await.outstanding.halalas();
            }
            if left == 0 {
                break;
            }
            self.turn(Step::Create).await?;
            self.turn(Step::Lock).await?;
        }
        for l in &self.loans {
            let taken = l.deducted + l.given;
            ensure!(
                taken == l.principal,
                "loan {}: {taken} was really taken (deducted {}, outside or in cash {}) of a loan of {}",
                self.name(l.id),
                l.deducted,
                l.given,
                l.principal
            );
        }
        Ok(())
    }
}

fn accepted<T>(result: Result<T, AppError>) -> Checked<Option<Did>> {
    match result {
        Ok(_) => Ok(Some(Did::Nothing)),
        Err(error) => refusal(&error).map(|_| None),
    }
}

fn number_of(month: &str) -> i32 {
    let (year, month) = month.split_once('-').unwrap();
    (year.parse::<i32>().unwrap() - 2027) * 12 + month.parse::<i32>().unwrap() - 1
}

/// Everything a run takes of `employee` for loans, all loans together.
async fn loan_lines(w: &World, run: Uuid, employee: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let taken: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum((l->>'amount')::bigint), 0)::bigint FROM payroll_payslips p, \
         jsonb_array_elements(p.lines) l WHERE p.run_id = $1 AND p.employee_id = $2 AND l->>'code' = $3",
    )
    .bind(run)
    .bind(employee)
    .bind(LINE)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    taken
}

/// Plays the seeds `first..last` and says how often each step was accepted.
#[allow(
    clippy::print_stdout,
    reason = "how often each step was accepted, read with --nocapture"
)]
async fn play(first: u64, last: u64) {
    let started = std::time::Instant::now();
    let mut tally: BTreeMap<Step, (usize, usize)> = BTreeMap::new();
    let mut failed = Vec::new();
    let (mut again, mut refunded, mut steps, mut unlisted) = (0, 0, 0, (0, 0));
    let mut undoable = (0, 0);
    for seed in first..last {
        // Shown when the test fails: a panic below names no seed.
        println!("playing seed {seed}");
        let mut game = Game::new(seed).await;
        let mut result = Ok(());
        for _ in 0..STEPS {
            let state = game.state().await;
            let step = game.choose(&state);
            result = game.turn(step).await;
            if result.is_err() {
                break;
            }
        }
        if result.is_ok() {
            result = game.finish().await;
        }
        if let Err(error) = result {
            failed.push(format!("seed {seed}: {error}\n  {}", game.log.join("\n  ")));
        }
        for (step, (tried, done)) in &game.tally {
            let sum = tally.entry(*step).or_default();
            sum.0 += tried;
            sum.1 += done;
            steps += tried;
        }
        again += game.skipped_again;
        undoable.0 += game.undoable.0;
        undoable.1 += game.undoable.1;
        unlisted.0 += game.unlisted.0;
        unlisted.1 += game.unlisted.1;
        refunded += usize::from(game.refunded > 0);
        game.w.db.drop_database().await;
    }
    println!(
        "seeds {first}..{last}: {steps} steps in {:?}; months skipped again {again}, seeds with money given back \
         {refunded}; on no list any more (new plan and run deleted, settled on the \
         loan) {unlisted:?}; undo possible / refused, as shown {undoable:?}; accepted/tried {tally:?}",
        started.elapsed()
    );
    assert!(
        failed.is_empty(),
        "{} failed\n{}",
        failed.len(),
        failed.join("\n")
    );
    // Not all refusals: every kind of step happened, and months really were skipped again.
    if last - first >= 6 {
        assert_eq!(tally.len(), 14, "{tally:?}");
        assert!(tally.values().all(|(_, done)| *done > 0), "{tally:?}");
        assert!(again >= 3, "{again}");
        assert!(undoable.0 > 0 && undoable.1 > 0, "{undoable:?}");
    }
}

/// `n` of four equal shares of the seeds, so they run beside each other.
async fn share(n: u64) {
    let seeds = std::env::var("LOAN_SEQUENCES").unwrap_or_else(|_| "0..32".to_owned());
    let (first, last) = seeds.split_once("..").unwrap();
    let (first, last): (u64, u64) = (first.parse().unwrap(), last.parse().unwrap());
    let at = |n: u64| first + (last - first) * n / 4;
    play(at(n), at(n + 1)).await;
}

#[tokio::test]
async fn generated_sequences_never_take_money_twice_1() {
    share(0).await;
}

#[tokio::test]
async fn generated_sequences_never_take_money_twice_2() {
    share(1).await;
}

#[tokio::test]
async fn generated_sequences_never_take_money_twice_3() {
    share(2).await;
}

#[tokio::test]
async fn generated_sequences_never_take_money_twice_4() {
    share(3).await;
}
