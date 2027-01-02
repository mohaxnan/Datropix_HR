# payroll (layer 3, module `payroll`) — card T-0121

Monthly payroll per legal entity: pay components, GOSI rates as data, runs, payslips, the comparison with the
previous month and the WPS bank file. Migration `0020_payroll.sql`; API `/v1/payroll/*` (bins/api `routes/payroll.rs`);
worker job `payroll.run.decided`; demo bin `demo-seed-payroll`.

## Flow
`DRAFT` → calculate → `CALCULATED` (re-calculate freely; entries editable) → review → `REVIEWED` (approvals request
`payroll_run`, default chain: OWNER, never the requester) → decision job → `APPROVED` (or back to `CALCULATED` when
rejected / returned / cancelled) → lock (manual, `payroll.run.lock`) → `LOCKED`. The database enforces the state machine and
freezes payslips / entries / totals once reviewed (triggers in 0020).

**Returned for changes (T-0185).** The job reopens the run on `request.returned`; a run that is still `REVIEWED` with a
RETURNED request (returned before T-0185, worker down) is reopened by `POST …/calculate`, audited `payroll.run.reopen`.
The returned request keeps its history and the approver's note (`GET /v1/approvals/requests/{approval_request_id}`) and is
never resubmitted: the corrected run is sent as a new request. Request facts: `month`, `legal_entity_name_ar` / `_en`,
`employee_count`, `gross_total`, `deduction_total`, `net_total` (halalas); requests before T-0185 lack the added ones.

**Entries after the calculation (T-0168, migration 0037).** Adding or deleting an entry of a `CALCULATED` run raises
`needs_recalculation` under the run's row lock; so does a refused lock. Only a calculation clears it. While it is raised,
review answers 409 `run: ENTRIES_CHANGED`, and the status trigger refuses REVIEWED / APPROVED / LOCKED on any code path.
A run approved before 0037 with a newer entry is sent back to `CALCULATED` by the decision job or by the lock.

**Everything else that changes the pay (src/inputs.rs, T-0217).** Loans, contracts, dates, leave, punches, penalties, GOSI rates and
settings raise no flag. Sending the run calculates it once more inside a savepoint, compares the payslips and rolls back: a
difference is 409 `run: INPUTS_CHANGED` with `employee:<code>` details and the reason, and the run gets `needs_recalculation`. A
new input of the calculation is covered without any code here. Attendance is compared up to the day the stored payslips counted.
The manual lock makes the same check (T-0219; it replaced its own checks of loans and objections): the refused run goes back to
`CALCULATED` with the payslips the approver saw, and is calculated and sent again by HR.

**Charges for custody items (src/custody_damage.rs, T-0154 B3).** Line `CUSTODY_DAMAGE`, held after loans and penalties: at most five
days' wage a month (`ART_91_MONTHLY_DAMAGE_CAP`) inside the rest of the half-wage budget. The rules are in the custody crate. A changed
case is `CUSTODY_DAMAGE_CHANGED` at sending and at the lock; the lock first locks the held cases, so a waiver waits. A charge he may
still object to is never taken, also in a run that is calculated early: it stands on the payslip as `OBJECTION_WINDOW` with the day (`until`;
none when he was not told of it yet), and the run warns `CUSTODY_CHARGE_WAITS`. Nothing is deducted before. Being told, that day or an objection passing between the
calculation and the lock does not refuse the run (`custody_damage::compared_on`, `only_waits`). The room for corrections is what loans,
penalties and these charges left.

**A change saved during that check (T-0223).** Only loans and taken-back leaves meet the run's row lock. For everything else, sending
and locking mark the audit trail before the check and read, as the last statement before the commit, what others committed since. When
one of these changes may move the pay of this run, the attempt is rolled back and starts again, three times at most, then 409
`run: PAYROLL_BUSY` (nothing was done). No other module waits. `inputs::NO_INPUT_ACTIONS` names the changes the calculation never reads;
whatever is not named counts. Punches count only when they may be of a day the run counts (`attendance::report::punch_spans`), so a
device that records the new month holds nothing up. Two rules hold this up: **whatever changes an input of the pay writes its audit row
in the same transaction**, jobs too (`audit::record_decision`), and **whoever makes the calculation read something new takes its action
out of that list**. A change whose commit comes after the last statement counts as made after the lock.

## Pay history (src/history.rs, T-0168)
`GET /v1/payroll/employees/{id}/pay-history?year=` (`payroll.run.read`): the months of a year with a payslip or an entry of
that employee, newest first, in any status, with the totals of the LOCKED months only. Stored payslips, nothing calculated
again; calculated pay, never proof of payment. One payslip read (HR or own) carries `component_names`: the company's
names of its component codes. `reporting::component_labels` gives a report one name per code (the newest).

## Free names (src/entry_names.rs, T-0180, migration 0041)
An addition or a deduction is a listed type or a name HR types (`name_ar`, optional `name_en`). The company remembers a name
once per kind with its own line code `NAME_…`: `match_key` (Unicode NFKD, then spaces, case, diacritics, Arabic letter forms and
digits) decides when two spellings are one name; the first spelling stays. Everything groups by CODE, never by name.
- The name is copied to the entry and, by the calculation, to the payslip line: a later change never touches a payslip.
- Codes and names of lines the calculation writes itself (`SYSTEM_LABELS` + everyday names such as "absence") are refused for
  entries and company components: such a code would count as pay not earned and escape the Art. 93 limit. Exception:
  `ADVANCE_RECOVERY` as a manual deduction (a listed type). Rows saved before the rule stay readable and calculate as before.
- `GET /v1/payroll/entry-names?kind=&q=` (`payroll.run.edit_amounts`) offers names; `other_kind` = the name exists in the other kind; `overtime_ways` = how overtime is paid in that pay group (s3o-9).
- The note is for HR only. Names and notes are in no audit row, log or notification (the audit row has the code, and the `reason` when one was given).

**A save that is sent again (q406-1).** `POST …/entries` takes an optional `idempotency_key` (UUID, one per opened form). The same
key with the same content answers with the stored entry and changes nothing, also when the run has closed since; two at once wait
on the run's row lock. Other content or another run: 409 `idempotency_key: KEY_REUSED`. Unique per company (index in 0041). A
deleted entry leaves its key in `payroll_runs.deleted_entry_keys`, so a late repeat is refused too (q412-1).

## Who changed an amount, and what is behind an automatic one (src/entry_history.rs, T-0278 S0 step 2)
`GET /v1/payroll/runs/{run_id}/employees/{employee_id}/entry-history` (`payroll.run.read`, as the list of entries): each entry of the person, also a
deleted one, with its events oldest first: time, who (his employee record; null when the user has none), source, the whole entry before and after, reason.
- **The audit log is the only store** (`audit::history`). A change row holds only what changed, so the events are read backwards from the entry as it is,
  or from the row of its deletion. A new field of an entry that the history has to show goes into `audited()` and `SHOWN`.
- **`reason`** (3–300 characters, optional) with adding, bulk, changing and deleting: the one free text of an entry that is in the audit row (decision on
  the card); the note still is not. A deletion sends it in the body, never in the address (access logs). A change of nothing writes no event and keeps no reason.
- **Automatic amounts are no entries**: they are payslip lines without an entry id, and their codes are refused by hand (`RESERVED_CODE`). So nothing
  that comes from an approved request or a confirmed sheet can be changed or deleted in the run.
- **A loan paid out with the run** (T-0279 S5): line `LOAN_PAYOUT`, one per loan, named after its type. Added last in `runs::calculate_up_to`,
  after every limit, share, correction and court hold; `calc::wage_due_of` leaves it out. So it is in gross and net, and in no base. It
  waits (warning `LOAN_PAYOUT_WAITS`) without a contract, with a last day, without the needed consent, or when the net is below zero.
- **`facts.sources[]`** names the record behind them (violation, loan, custody charge, leave request) with its part of the line. Written by the calculation
  because a penalty deducted in part no longer names its run after the lock. Not compared by `inputs`: a run calculated before is not out of date.
  Leave: on a confirmed day the request the sheet has, else the one approved now (`RunMonth::leaves_behind`, the rules of `leave_as_confirmed`);
  the amount is null when several requests share the line. Overtime, absence and lateness have no record here: see `facts.attendance`.

## Change a salary from a date (src/salary.rs, T-0278 S0, migration 0125)
`GET /v1/payroll/employees/{employee_id}/salary?on=` (the pay of a day, to fill the form) and
`POST /v1/payroll/employees/{employee_id}/salary-changes` (contract pay + every recurring allowance from a date, reason 3-300).
- One transaction: a row of `contract_pay_changes` (`people::pay_changes`), a SALARY_CHANGE line in the employment history, the
  allowances (the old row ends the day before, a new one starts), the runs marked stale, one audit event `payroll.salary.change`.
- **No day splitting.** A month is paid whole by what is in force on the person's last paid day of it, as for a new contract. A
  change on the 15th therefore pays the whole month by the new pay. Unless the run says FROM_ITS_DAY ("A salary change inside the month").
- An allowance stops where the contract's pay stops: both are read on the last day of the person, his contract or the month,
  whichever comes first (q970-10).
- An allowance with a last day of its own keeps it: with a new amount, and when it is taken away and given back from the same date
  (q970-14). Given back from another date it is a new allowance without a last day, unless a later change ends it.
- `tests/salary_db.rs` compares generated sequences of changes with the rule above (`SALARY_SEQUENCES=<first>..<last>`).
- **Closed months**: the date must lie after the last month whose run pays him and is sent, approved, locked or SKIPPED (409
  `MONTH_CLOSED`, `time_locks::runs_paying`). Trial runs do not count.
- **Later pay** (a later change, contract or allowance): 409 `LATER_PAY_EXISTS` with the amounts it moves (`later[]` of the read has the
  same) until `keep_later_changes`. What was entered for a later date
  stays and is always named, also when it equals the pay before it; the rest follows and is named in `moved_later` (b970-2, q970-12).
- **The kind** (src/salary_kinds.rs, migration 0171, T-0280 S7): `kind` RAISE or CORRECTION, kept with the change and in the employment history. A correction starts
  in his open payroll month: 409 MONTH_CLOSED before it, also with `check`, and CORRECTION_SCHEDULED after it. Without a kind everything is as before.
- **A raise whose closed months are not paid** needs a choice and a reason of its own (`past_not_paid`: `agreed_from`, `reason`); without it they are paid (next
  point). It is recorded from the first day after his last closed month (409 NOT_FIRST_OPEN_DAY), so the closed months go on reading the pay they had: no changed
  day, correction or reopening brings it back or takes it away. Whoever approves the first run that pays it (a skipped one pays nobody) reads
  who, why, and per month whether it is unpaid, open again, skipped, paid by a later change or only partly paid by one (with both amounts): `GET /v1/payroll/runs/{run_id}/raises-without-past-pay`. Whoever chose it
  does not approve that run in somebody's place, the account owner excepted. A later raise dated in those months pays it too, and its preview says so per month (`raise_left_unpaid`, part
  of `check`).
- **Dated in a closed month** (src/salary_preview.rs, T-0280 S7): `POST …/salary-changes/preview` shows what the change would owe per closed
  month and stores nothing. A LOCKED month of his legal entity is worked out at the pay before and at the
  new pay, from the days and minutes of its payslip (after its corrections), with the day rules and formulas its run kept. Typed amounts,
  loans, penalties and social insurance are not in it; the insurable wage is named before and now. SKIPPED, NO_RUN, NOT_PAID and
  OTHER_LEGAL_ENTITY months are named, not worked out. Overtime that was paid by hand follows the wage too: `outside_run` of its month says
  before, now and the difference, in no sum, and HR pays it by hand, for no run does. "Before" is the pay that is recorded today; a month
  that was paid with other amounts has `paid_differs`, and that gap is a matter of a correction, not of the raise. The change is written and
  rolled back, so nobody can be shown another rule than the one that pays.
- **Saved with the `check` of that preview** (migration 0152): worked out again with the runs held, and refused (409 `check` CHANGED) when
  anything comes out another way. Each closed month gets a correction of its payslip (section on corrections) that names the change: the next
  run pays it on lines of its own, `CORRECTION_ADDED` with `correction.salary_part` (basic salary, each allowance, DAYS_AND_HOURS), "other earnings" in the bank
  file. One change pays a month once (unique key, also with two requests at once); who saved it is a maker of the paying run; what dearer days and
  minutes off cost comes off these lines, so none is below zero. A later correction of the month starts from the new pay and never
  moves its social insurance: the new insurable wage is reported by hand. Like every correction it keeps its month locked (the
  refusal to reopen names the change) and can be taken back, audited, until a run that has it is sent. Taken back, the same change never pays that month again (the unique key keeps the row, q1057-1): the way
  out is a correction of the payslip from the data of today, which finds the new pay. Overtime paid by hand is in no amount of it: the correction keeps
  the hours (`salary_change.outside_run`, migration 0155), the run that pays the correction names them among the amounts outside it
  (`SALARY_DIFFERENCE_yyyy_mm` in `outside_run` of the payslip), also when nothing else is owed, and HR pays them by hand. Once that run is
  locked they are due in its list of amounts paid by hand like the others, and recorded there once (below zero: nothing to pay). When he has
  left, FINAL_SETTLEMENT closes it with the hours still named.
  Without `check`: 409 `MONTH_CLOSED`, as before.
- **A day of that month that changes after the raise** is priced at the new pay (`attendance_rates` of the correction, 0155): given back or
  taken, by the last raise that stands; days taken off by hand count first on the lower pay. What a salary had settled before the raise, the
  raise prices again and pays itself, once (409 `effective_from` CHANGED_DAY_UNKNOWN when the payslip does not name the sheet of that day). Not
  priced: a change HR settled outside payroll. The preview and the saved answer name those days per month (`days_settled_outside`), and what
  they are worth more is settled there too.
- **A correction from the data of today** does the same for its month (q1077-2): it keeps what the days are priced from, and pays once what salaries
  had settled for changed days at another pay. So a raise that was taken back and then corrected leaves nothing behind. A correction that
  starts from what was paid keeps nothing, and neither does one where a part of the pay stays as it was paid or was typed: the one before holds.
  When it moves what the days and hours are priced from it names the days settled outside payroll (`attendance.days_settled_outside`), and it is
  refused while a run that is sent or approved settles a changed day of the month (409 `draft.start_from` DAY_IN_SENT_RUN): that run has the price of
  before. A correction is not taken back as a mistake once a sent, approved or locked run settled a changed day at its pay (409 `status` DAY_PRICED):
  the run is sent back, or after the lock a new correction settles the month and the day.
- **Days taken off by hand that a correction changes** (q1094-3) move what a changed day of the month is worth where its days without pay are counted
  together (a change of pay inside it, or a day basis somebody chose). A later difference counts the days by hand of the last correction that stands. A correction that works the
  whole month out at the pay of today prices a settled day again; one that keeps or types a part of the pay does not, so it is refused once a sent,
  approved or locked run settled such a day (409 `draft.lines` DAYS_BESIDE_SETTLED_DAY), and it is not taken back after that (DAY_PRICED).
  The lines of the other days without pay are not kept beside such a change (400 `draft.keep[n]` MOVES_WITH_DAYS_BY_HAND, q1094-6).
- **Who may save it:** the rights below are enough, `payroll.run.edit_amounts` is not asked for (q1057-3). Whoever may change a salary decides what
  is owed, never for himself, and the paying run still needs its approval, where he counts as a maker.
- **Two closed runs of one month that paid him** (no run is made so today): his pay group of the month names one of them, so the other refuses the
  raise (409 `effective_from` NOT_IN_RUN) instead of counting it twice. Way out: a later date, or a correction of the payslip by hand.
- **Somebody who joined in a month whose run was locked without him** (src/late_joiners.rs, migration 0167, T-0280 S7): each month from
  the one he joined in until his first payslip whose run was locked without him is a row of every run that covers him, until somebody decides; he joined at
  most 12 months before the run (`MONTHS_BACK`), older is not looked for: `GET /v1/payroll/runs/{run_id}/late-joiners`. The amount is what the locked run would have
  paid: its day rules, the formulas it kept, his days and his pay. The days and minutes of a confirmed attendance sheet count; without one nothing is taken off, and
  `attendance` NO_SHEET says it. Overtime and additions are entered in the open run. No loan, penalty or limit, and no share of social insurance: the insurable
  wage is named and reported by hand. Nobody is paid before somebody decides: until then his payslip has the warning JOINED_IN_CLOSED_MONTH, which does
  not keep the run from being sent: a month that is still undecided when it is locked is a row of the next run again. PAY (with the `check` of what was shown) is paid once by the
  next run that covers him, on lines EARLIER_MONTH_PAY with `earlier_month`: one for each part of his pay where that run shows the days before joining on lines of
  their own, else one ("other earnings" in the bank file; no wage of this month for the limits of deductions). PAID_OTHERWISE needs a reason and pays nothing; it is the only
  answer where the month cannot be worked out, and where he was in another legal entity, which owes it to him itself. Either is taken back, with a
  reason, in an open run of his pay group and until a run that pays it is sent. Until then the month is worked out again: when his first day, his pay or
  his sheet of it changed, the decision is `changed`, no run pays it, the warning stands and it is decided again. What a change after that gives, a raise
  from before it too (`not_calculated` PAID_WITH_LATER_RUN), is entered by hand. Who left before the month of the run is covered by none: the
  runs of his last pay group go on naming him (`left_on`, `problem` LEFT), only PAID_OTHERWISE answers, and his final settlement reads what is open
  from `late_joiners::owed_to`, months of any age, and answers it (`answer_for_settlement`): PAID_OTHERWISE, or IN_SETTLEMENT with the addition that pays it. Without
  that addition the month is open again (`released_by_settlement`). A deleted run leaves it owed. While a decision stands the locked run is not reopened (409 `run` RUN_HAS_LATE_JOINERS,
  and a trigger). Nobody decides about himself, and who decided PAY does not approve the paying run in somebody's place.
- `expected_version` belongs to one date: read the salary again when the date changes.
- Rights: `people.employee.write` + `payroll.run.read`, and `payroll.component.manage` when an allowance changes, company-wide. Never
  one's own (409 `OWN_RECORD`).
- Lock order: month order, pay components, employee, contracts, components, runs (`NOWAIT` → 409 `PAYROLL_BUSY`).

## Before the run, and the steps of the month (src/month.rs, T-0202)
`GET /v1/payroll/months/check?legal_entity_id=&month=` (`payroll.run.read`): everyone whose salary would not be paid or not rightly,
one entry per person with all reasons, what each does (`STOPS` / `CHANGES`) and where it is repaired (`place`, `record_id`).
- **No second set of rules.** It runs the calculation in a transaction that is always rolled back, with a run that exists only there when
  the month has none, and turns the payslips' warnings into reasons. A new warning appears by itself (place `RUN`). What the bank file
  leaves out comes from `wps::skip_reasons`, a loan that is not paid out from the condition of `loans::payroll::hold_for_run`.
- It costs a calculation and holds the same rows meanwhile: a loan change at that moment gets 409 `PAYROLL_BUSY`. Load it when
  somebody looks at it, do not poll it.
- A run that was sent is not calculated: the warnings are those of its stored payslips.
- `NO_CONTRACT` of a payslip is `CONTRACT_ENDED` here when an earlier contract exists. `CONTRACT_ENDS_IN_MONTH`: the calculation pays the
  whole month although the paying contract ends inside it. Warnings about the whole month stand in `month_notes`.
- `open_differences`: changed attendance days of earlier months that nobody is paid for yet, whatever month they wait for (T-0231, below).
- Not here: active employees a run leaves out, and the stop before approval. T-0150 uses this check for both.

`GET /v1/payroll/months/state` (same right): ATTENDANCE, REQUESTS, CALCULATE, SEND, APPROVE, LOCK, exactly one of them `NOW` until the run is
locked, each with the people it waits for. Reads only. REQUESTS does not hold the run (`required` false); ATTENDANCE does, unless the
company takes attendance from elsewhere (T-0149).

## All pay groups of a month (src/month_overview.rs, T-0278 S0 step 3)
`GET /v1/payroll/months/overview?month=&legal_entity_id=` (`payroll.run.read`, company-wide like the run list; the legal entity is only a filter):
one row for each pay group that is on, for the landing page. `GET /v1/payroll/runs?month=` is the list with the same `month`.
- **It calculates nothing and has a fixed number of queries**, whatever the number of groups, legal entities and people (tested by counting them).
  A new field is read for all groups in one statement, or it does not belong here.
- `people_count`: whom a calculation would make a payslip for now (`people::payroll::employed_in_period` +
  `pay_groups::groups_of_people`, the rules of `crew`). Not the stored `run.employee_count`, which is 0 before a calculation.
- `run`: the run as the list shows it, null without one. A group has at most one run a month, so a trial run stands in the same place: `run.is_trial`.
- `left_out`: rows of `payroll_run_exclusions`, read in one statement with the run. Null = not known (no run, DRAFT, SKIPPED), never 0: only a
  calculation knows it.
- `next_step`: `month::steps_of`, with the waiting requests of the group's own people (the month state counts those of the whole legal entity).
  Null when LOCKED or SKIPPED, and for a trial run that is calculated.
- `blocked_by`: `month_order::oldest_unclosed`, the function that refuses a new run with PREVIOUS_UNCLOSED. It does not say
  that a new run would be accepted: EARLIER_THAN_LATEST and MEMBER_MONTH_UNRUN are refusals of their own.
- A group that is turned off is not listed, also for a month in which it had a run; that run is in the run list.
- `steps` (T-0280): `month::steps_of` for the group, and `month::say_who` names whom each waits for, the one way of the month state too. The
  managers of a group stand beside the holders of the company right, as far as their role goes (`group_rights::managers_with`).
- `unrun_months`: every month of the rule of `oldest_unrun_month`, in one statement for all groups.
- `health` (src/month_health.rs): what the check of the month counts as stopped, from the stored payslips and the bank facts of today. Nothing is
  stored for it: a check of a month without a run leaves no share. A new reason that STOPS a salary in `month::check` belongs here too.

## Page of all months and of a run (src/employee_months.rs, run_added_people.rs, run_activity.rs, T-0280)
- `GET /v1/payroll/months/of-employee`: the group that pays somebody in each month. A month with a payslip is that of its run, whatever his
  placement says today. Who may not know of leavers is told nothing after the month the group runs next.
- `GET /v1/payroll/runs/{run_id}/added-people`: `pay_groups::crew` less the payslips; before the first calculation who was recorded or placed
  since the run was opened.
- `GET /v1/payroll/runs/{run_id}/activity`: the audit log of the run and the decisions of its approval requests (`approvals::decisions`). A
  reason leaves the log only for whoever may read it; `reason_withheld` says that there is one. Amounts of a person are never in it. The
  return of an approval and the reopening it causes are one line.
- All three answer a payroll manager of a group for his groups only.

## Attendance of a run (src/attendance_month.rs, attendance_difference.rs, run_attendance.rs, T-0149 part 3)
`payroll.attendance_source`: `CONFIRMED_SHEET` (default), `LIVE` (as before; this is how a company turns the rule off) or `NONE`.
- **Read once, stored with the payslip.** `facts.attendance` keeps the source, the versions of the sheets, what counted, the wages used and
  the differences settled. No column and no table: "which sheet did this run use" is always read from there (`used_by`).
- **Open sheet = trial**: calculated with the sheet as it stands, warning `ATTENDANCE_NOT_CONFIRMED`. Sending: 409 `run: ATTENDANCE_NOT_CONFIRMED`,
  or `ATTENDANCE_CHANGED` when a sheet was confirmed or opened since (`gate`; the list shows `needs_recalculation`). Locking: `ATTENDANCE_CHANGED`
  when a sheet the run used is not in force any more; the run goes back to CALCULATED. Reopening holds the run's row, so it never passes a
  sending; a confirmation writes an audit row, which starts the check again.
- **A sent run keeps its way of reading** (`Basis::of`): another setting, or an upgrade, never makes it bounce. A payslip without
  `facts.attendance` is from the release before and is read as that release did (`Reading::Before`). Do not remove that path while such runs
  can still be APPROVED.
- **What counts**: absences not excused; late, early-leave and short minutes not waived, by the policy stored with the sheet, all of one day
  together at most the day; accepted overtime in the line OVERTIME with the entered minutes. Early leave and short hours are never deducted
  from LIVE. Approved short absences (T-0207) are deducted from no source. A missing punch never costs anything.
- **Leave** is deducted by the leave module as it is now, but on a confirmed day as the sheet has it (`leave_as_confirmed`), else one day would
  be taken as absence and as leave, or again by its difference. A sick day taken back since keeps the unpaid share it had at the confirmation
  (`leave::payroll::lost_share_on`, from the request, which is never deleted); only its difference gives it back (q525-1).
- **Somebody who moved** has the sheets of both legal entities; both must be confirmed.
- **Twice?** Overtime entered beside overtime of the sheet: both are paid, warning `OVERTIME_TWICE`; days added beside a difference that pays a
  day back: `ADDED_DAYS_MAY_REPEAT`. Sending then answers 409 `run: MAY_PAY_TWICE` with the people, until the entry is gone or HR sends
  `accept_repeats` = the mark of the list HR saw (`repeats_check`: persons, reasons, amounts; audited). Another list by then: 409
  `accept_repeats: CHANGED` with the new one (q529-3). Days taken off by hand beside absence: the older warning `DEDUCTED_DAYS_MAY_REPEAT`, which stops nothing.
- **Another source than the last locked run**: `ATTENDANCE_SOURCE_CHANGED` on every payslip, once, so nobody overlooks the switch.

**Differences.** What HR added to a salary is one line per earlier month, `ATTENDANCE_DIFFERENCE_yyyy_mm`, named after it: the earlier month
priced twice (`Taken::pay`) with the policy of its sheet and the wages kept on its payslip. No social insurance. Paid: added after the caps were
read, as a penalty refund. Taken: only with his written consent and inside the half of Art. 93, see below. Only when the earlier payslip used that very version; otherwise the
warning `ATTENDANCE_DIFFERENCE_NOT_PAID`. Once: no run takes an id that a payslip of another run holds; when the run it was added to is locked
without it (no contract), the next one takes it. The employee is told when the run is locked.

`GET /v1/payroll/runs/{id}/attendance` (`payroll.run.read`) is the block of the run page: source, state (LIVE, NONE, OPEN, READY, USED, CHANGED), sheets,
overtime from the sheet beside the entered one, people left out, differences.

**Who can confirm the sheet, and the reminder (T-0278 S0).** While the state is OPEN, `waits_for` / `waits_for_count` / `waits_for_you` say whom the
run waits for, from the rights only, never an assumed manager: the holders of `time.sheet.confirm` for the legal entity, or, for a sheet its
approval chain reviews, whoever decides the request now (`attendance::sheet::waits_for`). `POST …/attendance/remind` (`payroll.run.manage`) tells
them, never the one who presses: `ATTENDANCE_SHEET_REMINDER`, or `APPROVAL_REMINDER` through `approvals::remind::press`. Once a Saudi day for a
sheet: the notices are the record, read under the lock of the sheet's row. Audited `payroll.run.remind_attendance`, listed in
`inputs::NO_INPUT_ACTIONS`. Confirming the sheet never calculates the run: a person presses "calculate".

**Waiting differences (src/open_differences.rs, T-0231).** `GET /v1/payroll/open-differences` (`payroll.run.read`) and `open_differences` of the
month check name every difference until a LOCKED payslip holds it: person, day, amount, salary month, and `state` = what it waits for. It only
reads; the amount is `attendance_difference::worth`, the arithmetic of the line. A month without a run passes nothing on: a person makes that
run. A month locked without it passes it to the next run, and the check of that run still names it (`IN_RUN` with another `salary_month`).
Whoever adds another reason to leave a difference out of a payslip gives it a state here.

**In a final settlement (src/settlement_differences.rs, T-0290, migration 0174).** Somebody no later run covers has his differences in his
settlement, priced by the same `attendance_difference::priced`, the days of a month one after another, so they add up to the line of a run.
`payroll_settlement_differences` keeps the choice and, from the sending on, the claim: `due` leaves a claimed one out, and the database refuses
to lock a run that names one. Lock order: settlement, sheets of the legal entity, runs that are not locked (`FOR SHARE NOWAIT`), claim.

**The last salary in a final settlement (src/last_salary.rs, T-0290 S-F1, migration 0176).** The months up to the last working day that no
sent or locked run has are paid by the settlement. There is no second arithmetic: each month is really calculated by `calculate_up_to`, for him
alone and as if he had left, in a savepoint that is undone. A rule added to a run is therefore in the settlement too. What a run settles besides
its own month (a correction, an earlier month, a given-back penalty) must be added to `only_a_run_pays`, else the settlement pays it and
the run pays it again. Approved trips and flight tickets are not offered to that calculation at all: the settlement names them and HR takes each in
(`trip_pay::take`, q1138-9), and the sending frees those the open runs of its months carry (`trip_pay::let_go`).
A run that was locked before keeps its own (`trip_pay::keeps_one`): that month is OTHER_AMOUNTS, HR leaves it out and the run pays both (q1181-1). Their item typed by hand into the
open run is paid with the month as any entry, and the settlement warns while a request is left. From the sending on the days stand in `payroll_settled_days`: `pay_groups::crew` leaves him out of their months and the
database refuses to lock a run that has him. Only the month of the last working day counts attendance past the cut-off day (`Leaver::is_last`);
an earlier month stops at it, for the next one starts after it. The sending also frees the loan instalments the open runs of these months hold
(`runs_of`), since the settlement takes the whole loan. Lock order: settlement, sheets, open runs (`FOR UPDATE NOWAIT`), loans, payslips, claim.

## What the law asks for before a salary is cut (src/deduction_limit.rs, src/sending.rs, T-0229, migration 0060)
- **Half of the wage due (Art. 93).** Every calculation stores `facts.deduction_limit` (wage due, half, taken, social insurance). Typed entries are
  never cut or moved; somebody above the half stops the sending. Social insurance alone above it stops nothing: nobody can split it (lawyer).
- **Court decision** (`payroll_court_decisions`): the only way past it, an amount or a share for one person. Ended, never changed; its reference is in no
  audit row, log or notice. Read live at the sending and at the lock, so ending it sends an approved run back.
- **Consent.** A difference of the attendance sheet against him waits whole (`facts.attendance.waiting`, carried as CONSENT_MISSING or
  ART_93_HALF_WAGE_CAP) and stays owed: no payslip holds its ids, so the next run finds it. `payroll_difference_consents` is keyed by person, month, amount
  and ids; the newest row counts. Typed PRIOR_OVERPAYMENT needs `consent_on` on the entry; a new amount or type drops it.
- **Contract ended** before the month and he still works: not sent before the renewal or his last day is recorded.
- `sending::stops_of` is the one list: the refusal of the sending, `GET …/sending-stops` and the check of the month read it. A new reason goes there.
- **A run without `deduction_limit` is from the release before.** Open: it asks for a new calculation (`outdated`). Sent or approved: `Basis::before_limits`
  reads its differences as before and nothing of this is asked at the lock. Keep that path while such runs can still be APPROVED.

## Who was paid (src/payments.rs, T-0150 slice 1, migration 0056)
`GET /v1/payroll/runs/{id}/payments` (`payroll.run.read`), `POST …/payments/record`, `POST …/payments/undo` (`payroll.run.manage`, one
constant `PAYMENT_RECORD`), `GET /v1/payroll/payslips/{payslip_id}/payment-history`. Spec: `ai-workspace/specs/ux/16-pay-the-month.md`.
- It records payments that a person made. Nothing here sends money, and nothing writes into a run or a payslip.
- One payslip of a LOCKED run with net above zero = one whole amount. No open row in `payroll_salary_places` = still due, so nobody can be
  forgotten. Every step is a row in `payroll_payment_events`; its `seq` is the `version` a change must send back.
- `moves()` is the one table of allowed moves: the server checks it and `allowed_actions` shows it. A new status starts there, then in the
  CHECKs and the trigger of the database.
- Every change locks the run's row first, is all or nothing (1–500 people) and takes an `idempotency_key`. Nobody records his own salary.
- `summarize()` is the only place that adds up: the page passes its rows, the run and the list of runs pass the same rows grouped.
- The lock marks the run (`payments_tracked`, set by a database trigger). Runs locked before 0056 are NOT_TRACKED: no row, no sum, no action.
- `GET /v1/payroll/open-payments` (src/open_payments.rs, T-0231, `payroll.run.read`): who is still due over all months, one list. A row = no open
  place, or NOT_RECEIVED. A new state of a place is not due there until somebody adds it to that query. CARRIED (T-0150 slice 3) is a row
  of its own with `with_month` (its home run, else the next run that was not sent; none: null) and its own sum `carried`, never in `due`.
- `methods` = what is offered: the bank, and cash with the recorded exemption (settings `payroll.cash_exemption_*`, Art. 90). A cheque is only read,
  never recorded anew (T-0229).
- The bank file (`wps.rs`) needs a LOCKED run and leaves out whoever has an open place (`ALREADY_PAID`); it takes chosen people.
- The employee sees status, date and method (`PayslipPayment`), never the reference, the reason, the note or who recorded it.

## Salaries paid together (src/transfers.rs, src/payment_blocks.rs, T-0261 S1, migration 0177)
`GET /v1/payroll/runs/{id}/payment-blocks` and the transfers of a run: make, pay, cancel, another day, one, the log. Rights as for "Who was paid",
with the roles of the pay group. It still only records; nothing is sent to a bank.
- A block = the salaries of a LOCKED run with one way of payment. `way_of()` is the one place that decides it. A salary that is paid or in a transfer stays in
  the block of that transfer, whatever his file says later (OTHER_WAY_NOW tells).
- Blocks = `net_total` − `below_zero` − `with_later` + `earlier`; the answer has every part. Without those three the sum is the net.
- A transfer is PREPARED (it holds its salaries: IN_TRANSFER for every other payment or carry, and the run is not reopened: RUN_HAS_TRANSFER), PAID or
  CANCELLED. One live transfer per salary: partial unique index `payroll_transfer_people_open`.
- Paying and cancelling go through `payments::pay_out` and `take_back`, so loans, history, audit and notices are those of a single record. What is
  recorded for people is a transfer too (`recorded_singly`), one per way. Undoing the last salary alone cancels its transfer with that reason.
- Nobody pays himself: his salary stays in the rest and the answer names him (`left_out`). After the bank file of a transfer was made with him in it he cannot
  mark it paid (409 `people` OWN_SALARY_IN_FILE): he would be open again and go to the bank twice.
- The bank file takes `transfer_id`. Whom it leaves out (`skipped`) leaves the transfer (NOT_IN_FILE) and is open again, since paying it pays everybody in it. They are
  stored as CANCELLED and told apart by their time: `closed_at` not after `file_exported_at`. Cancelling a prepared one after its file was made
  asks for `acknowledge_bank_file`. Made again, the file pays the same people or is refused (409 `transfer_id` BANK_FILE_EXPORTED): who was in the first one and
  is taken out by the second would be paid twice. It also keeps its value date and kind of money (0187), because another one has another reference and the bank
  would pay both: 409 `acknowledge_bank_file` until somebody says he knows; then that file is the one that is made again. Every run that has somebody in it is marked as exported; without it, people of a prepared transfer are left out (IN_TRANSFER).
- `GET …/payment-blocks/export?way=` is one block as a workbook (rows `src/payment_block_file.rs`, sheet `reports::payment_block`): account and identity number masked,
  only for a reader of every employee file. Needs the right of the bank file.
- Payments recorded before 0177 have no transfer: they are in the block of how they were paid.

## Did it arrive (src/receipts.rs, T-0150 slice 2, migration 0057)
`POST /v1/me/payslips/{run_id}/receipt` (`payroll.payslip.read_own`, the caller's own salary only), `POST …/payments/received` and
`…/received/undo` (`payroll.run.manage`): the sheet the employee signed.
- Statuses RECEIVED (by him or by the sheet, `receipt_via`) and NOT_RECEIVED. A received salary is paid; one that did not arrive has its own sum
  and keeps the month open. Silence does not, and never becomes "received".
- HR cannot take his "received" back, and after his "not received" only a sheet signed on that day or later counts, also when the payment was
  undone and recorded again in between. Taking a sheet back returns the payment to what it was, also to NOT_RECEIVED (trigger too).
- A sheet never silences him: he gets SALARY_SHEET_RECORDED and may still say "not received"; the sheet stays in the history.
- Notices: SALARY_PAID, one SALARY_RECEIPT_REMINDER (`unanswered`, daily scan of `today`, setting `payroll.receipt_reminder_days`),
  SALARY_NOT_RECEIVED to everybody who can record payments, SALARY_RECORD_UNDONE only to who was told SALARY_PAID.
- `announce` publishes `record.state_changed` of the run for the task engine: LOCKED at the lock and when a paid month opens again, PAID when
  nobody is due and nobody says that nothing arrived.

## With the next salary (src/carry.rs, T-0150 slice 3, migration 0063)
`POST …/payments/carry` and `…/payments/carry/undo` (`payroll.run.manage`), `GET /v1/payroll/runs/{id}/carried-salaries` (`payroll.run.read`).
- HR puts an unpaid salary with the next one, with a reason. Nothing is carried by itself: who is not paid stays "still due".
- The amount stands BESIDE the later net pay. The calculation never reads it, so insurance, limits, absence and totals cannot move.
- It is a state of the one open row per payslip: CARRIED. Paying it closes that row and opens a HANDED_OVER row with the same `home_run_id`;
  undoing the payment goes back to CARRIED at that run.
- Which run: until it is sent, "the earliest later open run of the legal entity", looked up and NOT stored. So the later run may be calculated,
  deleted or created without a word here. `carry::attach` (in `runs::review_once`) stores it when the run is sent; whoever has no payslip there
  is due in his own month again (NOT_IN_RUN, notice SALARY_CARRY_FAILED).
- `Standing` says where an amount is seen from a run: Own, Later (paid elsewhere), Earlier (paid here). Only where it stands it is paid.
- Locks: the LOCKED runs of the payslips in the order of their months (`payments::lock_runs`), then the open ones (`runs::lock_later_open`).
- In the answers the status of a carried salary is DUE (or what it is after the payment) and `carried` names the later month.

## Work days (src/work_days.rs, T-0198d, migration 0043)
Every payslip answers `work_days`: days of the month, days paid, days not paid with the reason and the amount each reason took
(`JOINED`, `LEFT`, `ABSENCE`, `UNPAID_LEAVE`, `SICK_LEAVE` per tier, `NO_CONTRACT`), and the days HR added or took off. It is READ
from the stored lines and facts, never calculated again: a locked payslip keeps it. `facts.employment` (first day, last day, full
wage) is stored since T-0198d; an older payslip says `NOT_EMPLOYED` without an amount for days outside the employment.

**Days by hand.** An entry may have `days` (whole, 1–31) instead of an amount: ADDITION → line `WORK_DAYS_ADDED`, DEDUCTION →
`WORK_DAYS_DEDUCTED`, both reserved. Note required. The entry stores the days only; each calculation makes one line per direction at the
daily wage (monthly wage / 30). Taken-off days are a deduction like any other manual one: never cut, they count for the warning
`MANUAL_DEDUCTIONS_OVER_HALF_WAGE`, which stops the sending (T-0229). GOSI does not move.

**The same day twice (T-0216).** Days by hand have no date. Two warnings of the calculation, nothing is refused or cut:
`DEDUCTED_DAYS_MAY_REPEAT` = days taken off by hand in a month that also has absence, unpaid leave or wholly unpaid sick days;
`UNPAID_DAYS_OVER_EMPLOYMENT` = all those days together exceed `employed_days`. The counts per reason are in `work_days.unpaid`.

**Changing an entry (T-0198).** `PATCH …/entries/{entry_id}` (`payroll.run.edit_amounts`): type or name, amount, days, minutes, note; employee and
kind stay. The result is checked like a new entry. `expected_version` = the `version` the person saw, else 409 `STALE_VERSION`; the
same change sent again changes nothing. A change of the note alone needs no new calculation. The audit row has both contents
without names and note text. A late repeat of the original save finds other content: `KEY_REUSED`, never a second entry.
`DELETE …/entries/{entry_id}?expected_version=` takes the same version (T-0116 q552-2): an entry changed since is not deleted
(409 `STALE_VERSION`), one already gone is 404.

**One entry for several employees (T-0198).** `POST …/entries/bulk` (`payroll.run.edit_amounts`, 1–500 people) stores the same entry for each or
for none; `employee_ids[n]: NOT_IN_RUN` names every refused person. One key covers the call without a column of its own: the
first employee (smallest id) gets the key itself, each other `key XOR employee id` (`bulk_keys`). A repeat must find all of them.

**The right to change amounts (T-0244 S3, migration 0099).** Every entry write (one entry, `…/entries/bulk`, PATCH, DELETE, the
Excel file, the files of an entry) and the names offered while typing need `payroll.run.edit_amounts`; creating, calculating, sending and
deleting the run stay with `payroll.run.manage`. A company can give one without the other: who prepares the run is not always who may
change money. 0099 gave the new right to every role that held `payroll.run.manage`, with the same reach. Each entry audit row has
`source`: `TABLE_CELL` / `ENTRY_LIST` from the optional query `?source=` of POST / PATCH / DELETE (left out = ENTRY_LIST), `BULK`
for `…/entries/bulk`, `EXCEL` for the file (in `after`; for a delete `after` holds only it). `source` is informational only, never used to
decide who may do it. Payslip corrections (store, cancel), difference consents and court decisions need both rights (s775-1).

## Deleting a run (src/run_delete.rs, T-0226, migration 0058)
`DELETE /v1/payroll/runs/{id}` (`payroll.run.manage`): only DRAFT or CALCULATED and never sent for approval, else 409 `status`
RUN_NOT_OPEN or WAS_SENT. Entries, their files and payslips go with it; loan installments, penalties and refunds it held are free
again (`release_run` of loans and discipline). Later CALCULATED runs with somebody for whom something became free get
`needs_recalculation`; a later run that was sent is refused at its lock by `inputs.rs`. `GET …/deletion` shows all of it before (the same
work, rolled back). The trigger of 0058 refuses a run that was ever sent as well, so no other code can delete one.
Corrections of earlier payslips that the run pays or takes are owed again as soon as its payslips are gone; `corrections::held_by_run` reads
whose they are first, so these people count as freed too.

## Reopening a locked run (src/reopen.rs, T-0244 S2, migration 0097)
`POST /v1/payroll/runs/{id}/reopen` (`payroll.run.reopen`, held by no default role; the owner holds every right) with `reason`
(10–500, kept only in the audit entry) and `expected_reopen_count` (the run's `reopen_count`, else 409 STALE_VERSION). LOCKED ->
CALCULATED with `needs_recalculation`: calculate, send (a new approval request; the approved one stays), lock again. Own payslips read
LOCKED runs only, so the employee does not see it meanwhile. 409 `run` RUN_HAS_PAYMENTS / RUN_HAS_CORRECTIONS / LATER_RUN_SENT /
RUN_SETTLED_DEDUCTIONS (a loan, penalty, refund or custody line: the lock settled it for good and keeps no per-run record to give it
back). It holds every later run of the legal entity (in month order) before it looks, so a sending cannot slip past (s776-1). Later open runs get `needs_recalculation`. The status trigger of 0097 refuses the same move in SQL and sets `reopened_at`.
- **Bank file**: a WPS export stamps `wps_exported_at`. Exported since the last reopening: 409 `acknowledge_bank_file` BANK_FILE_EXPORTED unless the request sends `acknowledge_bank_file: true` (audited; the reason should say what happens to the file sent to the bank).
- **Copies** (d776-2): before anything changes, each locked payslip is copied to `payroll_reopened_payslips` with the new `reopen_count`; never changed or deleted. `GET /v1/payroll/runs/{id}/reopened-payslips?reopen_count=n` (`payroll.run.read`) lists them by employee code.
- **Queued** (T-0244 S4 follow-ups, migration 0107): with `Prefer: respond-async` + `Idempotency-Key` the reopening is a queued
  operation (`payroll.run.reopen`, `run_operations::start_reopen`): right and reason checked first (403 / 400), the written reason
  goes to the audit entry `payroll.run.reopen_requested` (once per operation), the worker runs the same `reopen` as the member who
  asked and its audit entry names the operation (`reason_asked_with_operation`). The worker holds `UPDATE (reopen_count,
  reopened_at)` on `payroll_runs` (0107). The same key with another reason answers the first operation.
## Months close in order (src/month_order.rs, T-0244 S5, migration 0101)
`POST /v1/payroll/runs` answers 409 `month` EARLIER_THAN_LATEST (detail `latest_month:<YYYY-MM>`) before the entity's latest run
(q799-2) and 409 `month` PREVIOUS_UNCLOSED (detail `previous_month:<YYYY-MM>` = its status) while an earlier
run of the legal entity is neither LOCKED nor SKIPPED; the first run may be any month. `POST …/runs/{id}/skip {reason}`
(`payroll.run.manage`, reason 10-300): only DRAFT / CALCULATED, never sent (WAS_SENT), no entry (HAS_ENTRIES), no later run of
the entity (LATER_RUN_EXISTS); what the calculation held is released and its payslips go, as in a deletion, and
`loans::postpone_month` moves the free installment due IN that month to ONE month added at the end of its loan (T-0279); every
other installment keeps its month and amount, and a loan with nothing due that month is untouched, so a second skip of the
month moves nothing twice (MONTH_SKIPPED event, new schedule version, LOAN_CARRIED notice). A SKIPPED month takes no loan change (`time_locks::closed`). `POST …/unskip`:
back to DRAFT while no later run exists; installments stay in their added month until HR takes the loan's own skip back (T-0279). Create, skip and unskip
take one advisory lock per legal entity. The trigger `payroll_runs_check_skip` (0101) checks the same moves; the 0020 state
machine trigger fires only for rows that are not SKIPPED (WHEN clause), so a later body of `payroll_runs_check_status()`
keeps this intact.

### What a skip gives back (src/skip_items.rs, T-0244 S5 safeguards, migration 0105)
Decided by claude-orch 2026-12-27 from knowledge/payroll-exports-and-part-time.md §13: warn, never refuse. The skip first
calculates the month in its own transaction. When payslips have gross above zero it needs `wages_paid_outside: true`
(409 `wages_paid_outside` WAGES_DUE_CONFIRM, detail `wages_due_count:<n>`); this system never pays a skipped month later.
What the calculation held is stored in `payroll_skip_items` under the run's `skipped_at`: penalties, unpaid suspension days
(`discipline::payroll::held_by_run`), custody charges (`custody::payroll::held_by_run`), attendance differences (the
payslips' `facts.attendance.differences`) and the loan installments due that month (`loans::payroll::due_in_month`, each
settled outside in its added month, nothing else of the loan moves). The response (`released`) and `GET …/runs/{id}/skip-items` list them with totals per kind and the note
SKIPPED_WAGE_NOT_ADDED; on an open run the GET calculates and rolls back. `POST …/skip-items/{item_id}/close {outcome,
reason}` closes a PENALTY, SUSPENSION or CUSTODY_CHARGE once: SETTLED_OUTSIDE adds the month's share to `deducted_total`
as a lock does (whole = DEDUCTED with the skipped run, or RECOVERED), CANCELLED waives the rest (`discipline_violations.
waived_at`, 0105, never held again; custody WAIVED, the employee told). Refused when a run deducted of it since
(NOT_WAITING: `deducted_total` differs from `deducted_before`) or a sent run holds it (IN_RUN); a calculated run that holds
it gives it up and is marked for recalculation. A loan installment is found through its skip (`loans::lifecycle::moved_by_skip`),
also after later changes of the loan, and only the skipped amount is settled; its refusals: INSTALLMENT_DEDUCTED,
INSTALLMENT_SETTLED, INSTALLMENT_CHANGED, LOAN_REPLANNED, LOAN_NOT_ACTIVE, SKIP_UNDONE. A month opened and skipped again lists
once more what its earlier skip moved and what still waits (or a new plan replaced: LOAN_REPLANNED); nothing moves twice. The run
is not deleted while such an installment waits (409 `run` SKIP_MOVED_LOANS). Attendance differences are settled outside on their sheet (0065 move),
moved installments on their loan (409 `kind` NO_ACTION). A difference added to a skipped month's salary goes to the next
run, as one of a locked month does (`attendance_difference::locked_months`). Each run shows `previous_month_skipped`.

## Entries from one Excel file (src/entry_import.rs + entry_import/workbook.rs, T-0170)
Only for an open run, all with `payroll.run.edit_amounts`. No table and no file kept: the same file is sent for each step.
1. `GET …/runs/{id}/entries-excel/template`: one row per employee of the run, the names in use as a list. Audited (a count).
2. `POST …/entries-excel/check` (raw bytes): every filled row as READY, REFUSED (with `problems`) or ALREADY_SAVED, and `check`.
3. `POST …/entries-excel?check=…` with the same bytes: saves all READY rows in one transaction under the run's row lock. When the
   READY rows are no longer those that were shown: 409 `check: CHANGED`, nothing saved.
4. `POST …/entries-excel/refused` with the same bytes: the REFUSED rows as a file with the reason in Arabic, to correct and send alone.

- A row is recognised by what it says (employee, kind, name, amount or minutes, note), so the same rows in any file are saved once.
  Two equal rows inside one file: the second is refused (REPEATED_IN_FILE). Another amount = one more entry, `same_name_in_run` warns.
- Overtime is typed as hours (`2:30`, a time cell of Excel, or whole hours) or in the minutes column of older files; both in one row is
  refused, and so is 2.5 or 2,5 (`overtime_hours: DECIMAL_HOURS`). The hours column is a text column, so Excel changes nothing in it.
- **The last saved file** (T-0280 S5, `src/entry_file_record.rs`, migration 0147): the run answers `last_entry_file` (when, by whom, counts) to whoever reads it, and `GET …/entries-excel/refused` the
  refused rows (row, employee number, reason codes) to whoever may upload. No amount, name or note is kept; what does not look like an employee number (a name, ten digits or more, an IBAN) is not kept either. The next file replaces them; the
  lock, a reopening and the job `payroll.run.refused_rows_expire` after 30 days empty the rows and keep the counts; skipping or deleting the run deletes all. A file sent again saves nothing and leaves the record.
- Rows follow the rules of an entry typed by hand (`runs::entry_problems`, `stored_item`, `insert_entry`). Amounts are never rounded.
- Reading: `calamine` (rust_xlsxwriter only writes). The file is untrusted: 2 MiB, 10 MiB unpacked (measured before it is parsed), 1000
  filled rows, at most two files read at once. Formulas are never evaluated, the saved value counts. Text is written as text cells.

## The pay items of the company (src/pay_items.rs, T-0280 S2, migration 0129)
`/v1/payroll/pay-items` (read `payroll.run.read`, change `payroll.component.manage`): allowances, additions and deductions in one list; add, change,
switch off and on, delete. One store per kind, no second catalogue: ALLOWANCE = `payroll_allowances` (new; the amounts stay on the employees' rows,
which point to it by code), ADDITION / DEDUCTION = the company's names of the next section, and the ready types of `entry_names.rs` with what the
company changed about them (`payroll_ready_entry_types`). BASIC, HOUSING and OTHER of the contract are shown and are changed in the contract; only the
way HOUSING is worked out is set here (next section).
- **Off** is refused while an open run has an amount of the item (409 `stopped: IN_OPEN_RUN` + one detail `open_run:<run id>` per run, code = its month).
  Afterwards: offered nowhere, `NAME_STOPPED` for a new entry (typed, bulk, file) and for one more employee. Who has the allowance keeps it and is paid.
- **Names.** The calculation writes the allowance names of the day into `PayslipFacts::component_names`; a later rename marks calculated open runs
  (`needs_recalculation`) and never reaches a sent or locked one. A payslip calculated before has none: it is printed with the names of the employees' rows,
  which a rename does not touch. The names are no input: `inputs.rs` does not compare them.
- **One code, one name.** A typed name is matched with the names of the list only: the older name of a renamed item makes a new item. A sent code that
  has another name: 409 `code: CODE_HAS_OTHER_NAME`. A new allowance gets a random code (`PAY_` + 64 bits, `components::fresh_code`), or the reserved one
  when it has the name of a ready allowance; never one made from its name, so the code of a deleted item does not come back. A sent code that no allowance
  has: 400 `code: UNKNOWN_CODE`. Codes from older releases stay. A correction names an allowance the payslip does not have as the list does.
- **Delete** only what nobody ever used (409 `ITEM_USED`, with one detail per kind of use whose code is the number of people or runs; the database refuses it
  too). A ready item nobody used leaves the list (`removed_at`, and `stopped_at` with it, 0162), stands in `removed_items` of the list and comes back with
  `POST …/pay-items/{kind}/{code}/restore`. A ready item keeps both
  names (400 `name_ar: NOT_ALLOWED`; the same names may be sent). A name that a company gave a ready allowance before that rule stays.
- **Seven are ready** (`components::READY_ALLOWANCES`). The first use stores the ready names, not the spelling that was sent. The codes `PAY_READY_…` can stand for
  nothing a company has. A company with the same allowance of its own, by name or by an older code (FOOD, PHONE), keeps that one and does not see the ready one.
  Names, descriptions of ours and `older_names` are in the code; the names stand in the trigger function of 0134 too. «بدل النقل» typed by somebody is TRANSPORT
  (`is_same_allowance`), unless the company gave TRANSPORT a name of its own. Commission `starts_off`: no row = off; 0134 wrote a row, on, for every company before it.
- **Housing** takes a description of the company (`payroll_item_settings.description`), and its `version` is the one of its setting. Nothing else of it changes here.
- **What was printed stays:** `PayslipFacts::words` below 2 prints the names BASIC, HOUSING and TRANSPORT had before (`payslip_pdf::OLD_NAMES`);
  below 4 the name ADD_READY_KPI had before ML-1066 (`OLD_KPI_NAME`). A next renaming gets a number of its own.
- A new deduction needs its `legal_basis` here. A name typed in a run is remembered as before, without one.
- **Locked switch** (`switch_lock`): EXPENSE_CLAIM stays on while nothing fills it; switching off is refused.
- **The switch of HOUSING** is refused while a contract that runs, or a planned change of one, has housing, with the number of people. While it is off, every
  write of housing into a contract is refused with ITEM_OFF (`people::housing_item`, and the triggers of 0162). Both sides take the lock `housing_item:<tenant>`.
- **The example line** of a deduction of attendance (`item_example.rs`): `base-check` with a `sample` works the line out with the code of a run from the numbers
  typed. It reads no employee and saves nothing.
- `calculation`: FIXED_AMOUNT, or FORMULA for an allowance the company works out by one (next section).
- An allowance that the formula of another item names is neither deleted nor switched off (409 `IN_FORMULA`, and a trigger, 23503).
- `expected_version`: 409 STALE_VERSION. A ready item nobody changed has version 0 and no row.
- Lock order: allowance codes, open runs, the item.

## How a pay item is set, and formulas (src/item_settings.rs, src/item_rules.rs, src/formula/, T-0280 S3a, migration 0131)
`/v1/payroll/pay-items/{kind}/{code}/setting` (`?pay_group_id=`), `…/formula-variables`, `…/formula-check`. ADR-0018 with amendment 1.
- **One setting, two levels.** `payroll_item_settings`: one row per item and scope (company = `pay_group_id` NULL, or a pay group, which wins, value by
  value) with switch, payment way, way of working out and formula, under one `version`. No row = built in: on, IN_RUN (`ItemWays::built_in`: OUTSIDE_RUN for two ready additions), FIXED_AMOUNT, so a company that
  exists is paid as before. The company's switch is `stopped_at` of the item (one truth); a trigger raises the version of this row with it.
- **Only what has an effect can be chosen** (`offered_…`, 400 NOT_OFFERED): FORMULA for an allowance of the list and for HOUSING of the contract; OUTSIDE_RUN and BOTH for an addition (next section). Not yet:
  formulas of additions, a switch of an allowance per pay group. Deductions of attendance and leave: next section.
- **The engine** (`formula`) knows no database: parts → tree (`read`, every problem with its place) → exact fractions (`exact`, `work`) → one rounding at the
  end (`work_out_line`). Only the branch an IF takes is worked out; AND and OR stop where the answer is known. At most 400 parts and depth 12 (`Limits`). `sentence` reads it out in both languages.
- **Items are named by `code`**, not by an id: a ready allowance nobody touched and the allowances of the contract have no row, and a code never
  changes and never goes to another item. A kept formula that names an item deleted since says «بند محذوف», never the code.
- **`VACATION_DAYS`, `DAYS_TYPE`** are about a leave whose salary is paid ahead. No run does that yet, so they are 0 and WORKING in every run; annual leave taken
  in the month is in `WORKING_DAYS`. Their `description_ar` / `description_en` say so in the list of variables. T-0205 supplies the real values.
- **In a run** (`item_rules::SpokenRules::apply`, called by `runs::months_of` only): who has the allowance is paid the result, nobody gets it from the formula
  alone. `DAYS_IN_MONTH` / `WORKING_DAYS` are the pair a fixed allowance is prorated with, so `FIXED_AMOUNT / DAYS_IN_MONTH * WORKING_DAYS` is today's amount
  to the halala. Absence, overtime, unpaid leave and the limits of the law measure the full wage: there the allowance counts with the result of the same
  formula for a full month. In a month worked in part a day or a minute taken off is priced from `EmployeeMonth::days_wage`: an allowance
  counts there with no more than its paid days give. Overtime and days added by hand keep the full wage (ADR-0018, amendment 1, row 7). A correction stores only
  the lower wage, so a second one that starts from what was paid adds no days to such a month (WAGE_UNKNOWN: start from the data). The payslip
  keeps that wage (`facts.employment`, `facts.attendance.rates`) for corrections and later differences. Without a formula nothing is touched (`tests/formula_pay_db.rs` compares whole payslips).
- **Housing** (ADR-0018, amendment 2): the amount stays in the contract (`EmployeeMonth::housing`), the formula says what a month pays, and never less than the
  contract's amount for the days paid: `LineFormula::raised_to`. The full wage has the result for a full month; social insurance (`calc.rs`) counts the
  contract's amount. The end of service owes the full-month result and takes it (`eos::wage`, T-0280 S4a). No switch
  (`may_switch: false`): the contract owes it.
- **For others:** `full_month::full_month_pay` gives the housing and the allowances of a full month with the formulas in force, as the run's full wage has them. The group
  is the one he was in on that day, in his legal entity of that day; a penalty is priced so too (`pay_groups::of_people_on`, T-0295).
- **Shown, not used:** `item_rules::built_in` is the formula of BASIC and HOUSING as long as nobody states anything. It says what `calc.rs` pays; `in_force`
  leaves it out, so a run calculates, and its lines say, what they did before it existed.
- **It cannot be worked out, or is below zero:** no line, `facts.formula_stops`, warning FORMULA_STOPPED, and the run cannot be sent (`sending.rs`).
- **Versions.** `payroll_runs.item_rules` keeps the formulas of the last calculation. A run that was sent, or was ever locked (`reopen_count > 0`), is read
  with them, also by a correction later; every other run takes those in force. A change marks the calculated runs it reaches.
- **Circles** are looked for in the company and in every group that states something, also when a group goes back to the company's formula.
- Lock order: allowance codes, open runs, the item, the setting.
- Not built: the payslip PDF does not print the rule; the salary page shows the amount entered, not the result.

## An addition in the run or outside it (src/entry_ways.rs, T-0280 S3f, migration 0138)
- **The item** has one way or both with a default (`payment_way`, `default_payment_way` of its setting), for the company or a pay group; the group's pair wins as a whole. Built in: in the
  run. The rule on ways and default is the one of the loan types (`loans::types::chosen_ways`). Allowances and deductions: in the run only.
- **The entry** keeps its own `payment_way`. New without one: the default in force for the run's pay group, also from a file. A way the item does not have: 409 `payment_way`
  PAYMENT_WAY_NOT_ALLOWED. A later change of the setting moves no entry and marks no run; only a change of the entry's way or item is checked again.
- **Outside the run** = recorded, in nothing that is calculated: `runs::months_of` leaves it out, which the run and the corrections both use. So it is not in a line, gross, net, the bank file,
  the cost, the reports, the half-wage limit, the wage of the social insurance or of the end of service. It is in `facts.outside_run`, `RunColumns.outside_run`, the summary and the
  Excel table (column OUTSIDE_RUN and a note). Whether it was paid is recorded apart (next section).
- **On paper** (s3f-3): the payslip PDF shows them in a box of its own under the net (`payslip_pdf::outside_inputs`), the summary PDF in a section after the items. Both say "on record, to be paid by
  hand", outside every total. The approver of the run reads people and sum in the request (`outside_run_people`, `outside_run_total`), those of left-out people too.
- **Two figures, never set off** (s3m4-1, `columns::OutsideSum`): what is to be paid (`outside_run_total`, `outside_run` of a row and of the summary, `amount` of an item) counts the amounts above zero;
  what was recorded too much (`outside_run_excess`, `excess` of an item) stands beside it without its sign. One amount = one person and one code. Both PDFs, the Excel table and the facts of the
  request take the first; the request says the second apart, only above zero (`outside_run_excess_people`, `outside_run_excess`). Facts of a run sent before keep the figure they were sent with.
  Papers made anew for a run that was sent before this release show both figures apart, while its request and its stored payslips keep the old one.
- **Whom the run pays, in the request**: `net_total` and `employee_count` are of everybody with a payslip. `left_out_people` and `paid_net_total` (= the summary's `counts.left_out` and
  `in_run.net`, when it was sent) are in every request of a run; one without them was sent before they existed.
- **Raises without their past, in the request** (q1132-5): `raises_without_past_count`, only above zero: how many raises the run pays first that leave an earlier month unpaid, whole or in part, when it
  was sent; a month that is open again counts. Never who or how much: an approver without a right to the run reads it too.
- **The switch per pay group** (`src/entry_switches.rs`, s3a-5): `enabled` of the group's row, for a ready type and an own name, wins over the company both ways; null = follows. Every place that
  refuses or offers a name takes `EntrySwitches`. Off is refused (`IN_OPEN_RUN`) while an open run it reaches has an amount, so no switch moves an amount and no run is marked.
- A new reader of `payroll_run_entries` that adds amounts must leave OUTSIDE_RUN out.
- **Business trip, flight ticket and expense claim** (S3m-3, T-0297) start outside the run; the company may choose another way. The amount of an approved
  trip or ticket comes by itself (T-0270 and T-0297, below); that of a claim is entered by hand until T-0177.
- **Ready additions** (`entry_names::READY_ADDITIONS`): codes `ADD_READY_…`, which no company can have. A company that has one of these names as its own keeps it, and is not offered the ready one.
- **Ready deductions of S3l** (`READY_DEDUCTIONS`, same rule): `DED_READY_PENALTY` for a penalty that was not recorded as a violation (a recorded one is taken by the discipline module, line
  `DISCIPLINARY_DEDUCTION`), and `DED_READY_ADJUSTMENT`. The penalty, and an own deduction called absence or social insurance, answer `also_taken_by_system`: a warning, the system may take it too, and then both lines are taken.
  On a payslip, in the columns of a run and in its file such an own name has «(يدوي)» / "(manual)" behind it (`entry_names::on_a_line`), from the next calculation on.
- **Own descriptions without a row of the item**: housing and OTHER of the contract (`PATCH`, description only), and what attendance works out (`AttendanceItemInput.description`); in
  `payroll_item_settings.description` of the company's row (0134).

### Overtime by hand (T-0280 S3o, migration 0146)

- The item OVERTIME has the same ways (`attendance_items`: `payment_way`, `default_payment_way`), for the company or a pay group. Built in: in the run, so nobody's pay changes.
- An **entry** keeps its way. The overtime of the **attendance sheets** takes the default at the calculation (`entry_ways::sheet_overtime_way`); `payroll_runs.sheet_overtime_way` keeps it, and a run
  that was sent, or was ever locked, is calculated with what it kept.
- All hours are priced together, so the floor of the law and a formula that depends on the hours hold over both; by hand = all − what the run pays (`EmployeeMonth::overtime_by_hand`). It stands in
  `facts.outside_run` (code OVERTIME, with minutes), never in a line, the net or the bank file. Overtime is in no social insurance, end of service or leave pay, whichever way it is paid.
- A **later difference** of a sheet goes the way its month went (`PaidDifference.by_hand`). A **correction** cannot type overtime of a month that paid all of it by hand (409 PAYMENT_WAY_NOT_ALLOWED). The preview of a correction shows the hours by hand and says when the data of today gives others.
- It counts as pay in `inputs::pay`: a run whose amount by hand is outdated is neither sent nor locked.

## What was paid by hand outside a run (src/outside_payments.rs, T-0280 S3m-3, migration 0148)
`GET /v1/payroll/runs/{id}/outside-payments`, `POST …/record`, `POST …/take-back`.
- **One amount** = one person, one code, one run: the sum of that code in `facts.outside_run` of his payslip, whatever it is for. A new kind of amount
  outside the run is covered as soon as it stands there, with a code of its own. People the run leaves out are included.
- **No record = due.** Only of a LOCKED run; the day of payment may be earlier. No run, payslip or total changes, and the system sends no money.
- **Below zero** (q1047-7): a later difference of overtime by hand can be negative. More was then recorded by hand than is due, and NOTHING takes it back by itself: not this
  run, not a later one, not the end of service. It is listed as NOTHING_TO_PAY, is in no sum and cannot be recorded; the company settles it with him.
- **Taken back** with a reason: due again, the record stays in the history. A standing record keeps the run locked (409 RUN_PAID_BY_HAND, and a trigger).
- The right is its own: `payroll.run.pay_outside`, or the role of a pay group with PAY_OUTSIDE. Nobody does it for himself, the account owner excepted.
- Not built: a list over all months, the employee's own view and the payslip PDF (it says "to be paid by hand", also after it was).

## What a day or an hour taken off is priced from (src/attendance_items.rs, src/item_base.rs, T-0280 S3d, migration 0135)
`GET /v1/payroll/attendance-items` (`?pay_group_id=`), `PUT …/{code}`, `POST …/{code}/base-check`. Unpaid leave, sick days below full pay, absence, lateness, early leave, short hours.
- **Frame and base.** The frame belongs to the program (`item_base::frame`), the company or a pay group writes the base: full wage, basic salary, allowances in use. Stored is the WHOLE
  formula, as a DEDUCTION row of `payroll_item_settings`; `base_in` finds the base in it again. Changing a frame later means that the old one must still be read: runs keep it.
- **Built in: the full wage.** It is never kept or worked out (`item_rules::in_force`), so a company that states nothing is charged and shown exactly what it was.
- **In a run.** `SpokenRules::apply` works out the monthly base of each person into `EmployeeMonth::bases`; `calc::calculate` writes every line at the full wage as always, then
  `at_its_base` prices it from the base and takes the LOWER of the two (`LineFormula::lowered_to`). So no base can take more than today, sick days never more than Art. 117 leaves unpaid.
- In a month worked in part an allowance counts in a base with what its paid days give, like `days_wage`.
- A day exempt from attendance deductions (T-0284) is in none of the amounts and numbers of a payslip; `facts.attendance.exempt` says what was
  found on such days. Overtime and unpaid leave are untouched. Run, trial run and differences read it in one place, `attendance_month`.
- **Kept.** Formulas in `payroll_runs.item_rules`, the result per person in `facts.attendance.rates.bases`: later attendance differences, corrections that start from what was paid and the
  review of sick days read it there. A second correction of a month whose wage was read anew does not know the base: WAGE_UNKNOWN, start from the data.
- Below zero or a division by zero: FORMULA_STOPPED, only for who has such a line.
- **Switches** (`src/item_switches.rs`): absence for the company and a group; lateness, early leave, short hours and a missing punch for a group, over the company settings (`setting_key`), which stay the company's
  switch and are frozen in a confirmed sheet. Off: the facts stay on sheet and payslip, no line. `payroll_runs.item_switches` and `facts.attendance.rates.switches` keep what was stated.
- **The sheet knows them** (T-0280 S3i, migration 0140): `LockedMonths::sheet_switches` gives the attendance sheet what each person's group states, over the company's policy. A confirmation keeps it with
  the version, so a month is paid, and a later difference priced, by what both stated then; a change reaches it only when the sheet is opened again. A version from before 0140 has none: the company's
  policy judges its differences, the group's switch of now stands over it in an open run, but what it switches ON is not taken there (`Switches::before_0140`).
- **No effect** (`AttendanceItem.has_effect`): from live attendance only absence and lateness are deducted, without attendance neither. `enabled` alone does not say it.
- **A base that cannot be worked out** is kept as `ItemBase.problem`, never as a base of 0: a later difference of such a day is not priced (warning ATTENDANCE_DIFFERENCE_NOT_PAID), and a correction that starts from what was
  paid answers WAGE_UNKNOWN.
- **Missing punch** (MISSING_PUNCH, one day a case): only a case settled as NOT_WORKED on the attendance sheet, and only where `payroll.missing_punch_deduction` = DAY_RATE or the group says so.
  The minutes of such a day are not taken as well. An open or kept case costs nothing; live attendance knows no such answer.
- Days taken off by hand (WORK_DAYS_DEDUCTED) keep the full wage. 
- **Overtime** (OVERTIME, T-0280 S3h, migration 0139, an ADDITION row): base over the hour of the full wage, plus the premium of his overtime policy on the basic hour, which the base does not
  change. Floor (Art. 107): hour of the full wage + 50 % of the basic hour, with a day of at most 8 hours also where the company divides by the contract's day; below it the line is raised
  (`LineFormula::raised_to`, `calc::overtime_at`). Built in, the full wage is paid as before, without this floor for the contract's day. The base reads the full wage also in a month worked in part.
- **The whole formula of overtime** (T-0280 S3n, no migration): while the company setting `payroll.overtime_whole_formula` is on (off at the start), OVERTIME takes `formula` in place of `base`, for
  the company or a pay group, stored in the same place (`item_base::written` tells the two apart). It names the full wage, the basic salary, the days of the month (30), the hours of a day, the rate, the hours and
  every allowance in use, with all functions of the engine. Same floor and `raised_to`. A result that cannot be worked out for the hours of this month stops the line (`EmployeeMonth::overtime_problem`).
  Switching the setting off changes no pay: the formula stays in force, and a base can replace it. `ItemBase::own` keeps it with the rates of the month, so a later difference asks it for all hours of that month.
- **Penalties** (DISCIPLINARY_DEDUCTION, every penalty that takes money): built in is the BASIC salary. No run reads it and no change marks one. `full_month::PenaltyWages` answers the discipline
  module (port `discipline::PenaltyWage`, wired by the api) when a violation is previewed or recorded, with the group and the amounts of the day it occurred, at most the full wage; the amount is frozen
  there. The caps of a month stay counted on the basic salary (`calc::monthly_penalty_cap`).

## The annual ticket policy (src/ticket_policy.rs, T-0282, migration 0133)
`/v1/payroll/ticket-policy` (read `payroll.run.read`, change `payroll.component.manage`): one policy per company (`payroll_ticket_policies`) and a
cost per nationality (`payroll_ticket_costs`).
- A ticket request takes its family limit and its cost from here (next section); no run reads the policy itself. `BY_CONTRACT` can be stored, but no ticket is asked for while it is chosen.
- `GET` lists every nationality of an active employee and every one with a cost, with the number of employees. No cost = null, never 0.
- `PUT` saves the policy, `PUT …/costs/{nationality}` one cost. A cost can come before the policy: `pays` is null until it is chosen.
- One version for both (409 STALE_VERSION); 0 = nothing was ever saved. Without family 0 members are stored.

## Flight tickets (src/tickets.rs, src/trip_pay.rs, T-0297, migration 0175)
`/v1/payroll/tickets` (`payroll.ticket.read`, `.request`, `.request_on_behalf`, `.manage`). Who decides is the chain of the built-in type `flight_ticket`; a step of it opens the request without a right on it.
- **Our decisions until the rule is known, each in one place.** The year is the calendar year in Riyadh (`tickets::year_of`) and only the current one can be asked for; one request per year that waits or is approved
  (`ONE_A_YEAR`, and a unique index). No waiting time: whoever decides sees `hire_date`, `service_months` and `paid_in_month` (a locked run already paid a ticket for that year: a request counts for its own year, an item typed by hand for the year of its run). Every
  family member gets the full cost of the employee's nationality (`Today::terms`), up to the policy's number and to how many of his file are kept for travel tickets. The company pays the amount; it books nothing.
- **What stops a payment** is one `TicketProblem`. By contract, without a policy or with too many family members the request is refused. Without a cost it is accepted and only the last approval is refused
  (409 `ticket` NO_TICKET_COST): somebody with `payroll.component.manage` enters the cost first.
- **Frozen at the approval, paid once, cancelled, switched** as a business trip: `trip_pay::KINDS` and `trip_switch` serve both. Codes `TICKETS_STOPPED`, `IN_OPEN_TICKETS`. The first open run that ends in its year or later.
- The facts for conditions hold no amount. Somebody who leaves: his final settlement names the ticket and its ticket item pays it, as for a
  trip; what he asks for after the last working day of that settlement is paid by a run again (`trip_pay::TICKETS`).

## The hour rate policies (src/hour_policies.rs, T-0285, migration 0150)
`/v1/payroll/hour-policies` (read `payroll.run.read`, change `payroll.component.manage`): how many hours (3 to 12, whole) the day of a group of employees has when an hour is priced.
- **No policy = the contract**, weekly hours over work days, as before: no amount changes until a company chooses. At most one policy is the default, for whoever was not placed; taking the
  default off it goes back to the contract. The default is not deleted (409 DEFAULT_POLICY). Each number of hours once (HOURS_TAKEN).
- One policy per employee. Placing him in another takes him out of the first, and `moved` says out of which. `PUT` names who is added and removed, not everybody.
- **Overtime:** ÷ the day basis, at most 30, ÷ the hours of the policy, at most 8, whatever `payroll.overtime_day_hours` says; below `calc::least_overtime` the line is raised (`OvertimeBasis::raised_to`, or `LineFormula::raised_to` with a base).
- **Late, early leave, short hours:** ÷ the longer of the policy and his real day (`EmployeeMonth::hours_taken_off`), so an hour never costs more than he earns in one. His real day is the contract's, not the schedule's. The
  minutes of one day still count up to the contract's day.
- **Formulas:** `HOURS_IN_DAY` is the policy's hours; on a line taken off, the hours it was divided by.
- **Kept:** `payroll_runs.hour_policies` (employee id → hours) for a run that was sent or ever locked, `facts.attendance.rates.policy_hours` for later differences; a correction reads the run's. A change marks the calculated runs
  that were never locked.

## The business trip policies (src/trip_policies.rs, T-0283, migration 0136)
`/v1/payroll/trip-policies` and `/v1/payroll/trip-cities` (read `payroll.run.read`, change and list of candidates `payroll.component.manage`).
- An approved trip takes its amounts from here (next section). PER_DAY / PER_NIGHT says how the stay is counted; `total` of a destination is for one day.
- A policy is saved whole, with destinations and employees under one version (409 STALE_VERSION). `total` of a destination = its three amounts added.
- One trip policy per employee: 409 IN_OTHER_POLICY at `employee_ids[n]`; `GET …/candidates` names the other policy. Only active employees can be added;
  whoever leaves stays until he is taken out.
- One change of policies and cities per company at a time (advisory lock). Cities are added and listed, not renamed or deleted.

## Business trips (src/trips.rs, src/trip_amount.rs, src/trip_pay.rs, src/agreed.rs, T-0270, migrations 0173 and 0180)
`/v1/payroll/trips` (`payroll.trip.read`, `.request`, `.request_on_behalf`, `.manage`). Who decides is the chain of the built-in type `business_trip`; a step of it opens the trip without a right on it.
- **The amount** (`trip_amount::working`): the policy's amount for one day × the days of the trip; accommodation by the night has one less. The travel days of the city are a limit (0 = none). Nothing is
  rounded. `working` shows the parts. It is a proposal: `PUT …/{id}/amount` (`.manage` and `payroll.run.read`) types another one with a note, or says that it was paid outside payroll: then no run takes it.
- **No trip waits for a policy.** Without one, or for a city it does not have, the trip has no amount (`problem`) and is approved all the same. HR types the amount before, or once after, the approval; after
  it only somebody who neither asked nor decided (PARTY_TO_THE_TRIP), the account owner excepted. `needs_amount=true` lists these trips.
- **Four eyes.** Whoever changed the amount, also back again, does not give the last approval (CHANGED_THE_AMOUNT), the account owner excepted. Nobody sets the amount of his own trip.
- **The approver approves the amount he saw** (src/agreed.rs, q1151-2), for trips and tickets: the decision carries `seen_amount`; another amount by now is 409 AMOUNT_CHANGED. A missing one means he saw none.
  What he saw is stored in `agreed` in the same transaction (`approvals::LastApproval`) and the decision job copies it. An approval by the system has no `agreed`: the job works the amount out.
- **Paid once.** `pay_run_id` is the one run that carries a trip. `trip_pay::for_run` offers the trips to a calculation, `hold` keeps those on a payslip and frees the rest, `release` frees them when the run is
  deleted or its month skipped. First open run that does not end before the trip begins. The database refuses a change once the run was sent.
- **Cancelling** takes it off an open run (`needs_recalculation`); 409 IN_PAYROLL in a sent, approved or locked one.
- **Its item** (src/trip_switch.rs) is switched like the others, for the company or a pay group. Off: no new trip (`TRIPS_STOPPED`). It stays
  on while trips it reaches wait for a decision or a run (`IN_OPEN_TRIPS`) or an open run carries one (`IN_OPEN_RUN`). An approved trip is always paid, also in a group where the item is off.
- **Its days** are `time_trip_days` of attendance: no punch is asked for from the approval on; a confirmed sheet gets a difference (`BUSINESS_TRIP`).
- Somebody who leaves and is in no later run: his final settlement pays the trip, by an addition that names it or by the trip item typed by hand. No run takes it then (`trip_pay::settled`, q1150-1, q1150-3), nobody cancels one that is named there, and it no longer keeps the item switched on: one that carries it is neither sent nor locked (INPUTS_CHANGED, SETTLED_BY_HAND) until it is calculated again. Only a run that was locked before keeps it, and the settlement warns.
- Not covered: the answer of a run deletion does not count released trips.

## The company's names, put in order (src/company_names.rs, T-0170, migration 0044)
`GET /v1/payroll/company-entry-names` and `PATCH …/{code}` (`payroll.run.manage`): rename, stop, use again; never delete.
- A rename keeps the line code. Runs sent for approval or locked keep the old name: payslip lines carry it and are frozen, and
  their entries show the copy saved with them. Open runs show the new name (`runs::use_current_names`); a CALCULATED one that uses
  it gets `needs_recalculation`. Lock order: open runs, then the name, as a new entry does.
- A stopped name is in no suggestion and no template; a new entry with it: 400 NAME_STOPPED (`name_ar`, `code`, or `name` in a file).
- The new name is another remembered name (also a stopped or joined one): 409 NAME_TAKEN. A listed type: 409 LISTED_NAME.
- `legal_basis` + `legal_basis_note` (deductions only, migration 0054): what allows the deduction (Art. 92, R-DD-01), as HR recorded it.
  A record: no amount, limit or approval reads it; the Art. 93 room and `MANUAL_DEDUCTIONS_OVER_HALF_WAGE` are as before. Nothing is
  required to save an entry. The entry list of an open run answers `legal_warnings`: `BASIS_MISSING`, or `CONSENT_FILE_MISSING` when the
  basis is WRITTEN_CONSENT and the entry has no usable file. The note is never logged.
- Hints where a deduction by hand is above a special limit (`src/legal_limits.rs`; R-DD-01, R-DD-03): a loan above 10 % of the wage due, per
  entry; court debts above a quarter of it, damages above the wage of 5 days, per employee and month. Read from the last payslips;
  `amount` and `limit` come along. The listed type DAMAGE_OR_LOSS counts as damage; the other listed types get no hint.

## Joining two names (src/name_join.rs, T-0170, migration 0054)
`GET …/company-entry-names/{code}/join?into=` shows the effect, `POST …/{code}/join` with its `check` does it (409 `check: CHANGED` when the
effect moved). Same kind only, into a name in use; it cannot be undone.
- Entries of open runs take the other code and name (their `version` grows); a CALCULATED run gets `needs_recalculation`. Amounts stay:
  two entries stay two lines, and `employees_with_both` says who has both.
- Sent, approved and locked runs keep code, names, payslips, columns and reports, and an approved run is still locked as it is. One that is
  opened again reads as `needs_recalculation` (`runs_with_joined`); the calculation moves its entries first (`follow`).
- The joined name stays with `joined_into`, stopped for good. Typed by hand, in a file or as a code it gives the name that stayed, and
  the suggestions find that one by the old letters. Links are one step: joining b into c moves every name joined into b along.
- The month comparison counts a joined code as the one it was joined into. Nothing stored is changed for that.

## The correction of a locked payslip (src/corrections.rs, T-0203, migration 0055)
The locked payslip and its run never change. A row of `payroll_payslip_corrections` stands beside them: the paid lines, the right lines, the
difference, the reason. Spec and reasons: card T-0203, slice 1.
- **Right** = the month calculated again with today's data (`runs::months_of`, the reading half of a calculation) or the paid lines, then the
  values HR types. Loans, penalties, refunds, differences of other months and earlier correction lines always stay as they were paid, LATE too when the payslip
  did not use a confirmed sheet. What HR typed or kept once
  (`by_hand`) stays in later corrections too.
- **One day is settled once (T-0149).** Attendance is read as the corrected payslip read it (`Basis::of`). From a confirmed sheet: a day that changed
  later is the sheet's difference and no part of the correction (**the difference wins**); ABSENCE, UNPAID_LEAVE, OVERTIME and LATE are not typed
  (400 `USE_SHEET`); the preview says how many changed days wait on the sheet or were added to a salary. From live attendance: the correction
  takes the day, because a difference pays nothing against such a payslip (`ATTENDANCE_DIFFERENCE_NOT_PAID`).
  Known limit: a difference is priced with the wage on the payslip, not with a wage corrected later (card T-0203).
- **Preview, then save** with the preview's `check`: 409 `CHANGED` when anything moved. So a save that is sent twice is stored once.
- **Settled by later runs**: a line `CORRECTION_ADDED` / `CORRECTION_DEDUCTED` with `correction {id, month}` and the month in its name. Still owed = the
  difference less those lines on the payslips of other runs. There is no second counter; the row is locked while a run reads them.
- In his favour: in full. Against him: what half the wage leaves after everything else, the rest is carried; `consent_on` is required (R-DD-01).
- The line is no wage of the paying month: no social insurance, cap or award counts it. The employer's share is on the correction only.
- A run that was sent takes no correction made after the sending (`calculate_up_to`, `sent_at`), so it can still be locked.
- Closed by hand: `MISTAKE` (the last one of a payslip, while no sent, approved or locked run has a part of it) or `FINAL_SETTLEMENT` (he left and
  HR settled the rest there; it counts as settled, and the next correction starts from it). Until T-0152 nothing closes it by itself.
- The payment record (T-0150) knows only the net pay of locked payslips: the difference is paid once, inside the net of the later run, and the
  corrected payslip, also when it is still unpaid, is paid with the net it was locked with.
- "Paid now" (a correction paid at once, later slice of T-0150), when it comes, must count in `settlements_of`, or the next run pays the same money again.
- Lock order: corrected run, open later runs by id, correction. A new way to write a correction must keep it.

## The days before joining (src/calc.rs, T-0278 S7)
- `IN_PAY` (built in): each fixed component is the amount paid. `OWN_LINES`: each is the full month's amount, and after the fixed
  lines come EARNING lines **below zero** for the days before joining: `JOINER_DIFFERENCE_BASIC` and one
  `JOINER_DIFFERENCE_ALLOWANCE` per allowance; `of_code` names the component, `quantity` the days before joining. The paid amount is
  rounded once, the difference is the rest, so the two always add up to it. Days after leaving are in the amount of the component,
  never on a line of their own.
- An earning and not a deduction: the gross, the half-wage limit, the deduction limits, court holds and the bank file measure what is
  due, and pay for days before joining was never due.
- **Whoever reads a line by its code reads `PayLine::component()`** (or sums the codes): `BASIC` alone is the full month's pay. Read so
  by the bank file (`wps::split`, also `mudad`), `inputs::fixed_pay`, `work_days`, `corrections::right_lines` and the sums by group.
- `calc::days_of_thirty` is the only place with the rule of DAYS_BEFORE_JOINING: joined = 30 less the days before joining; left = the
  days employed, at most 30; joined and left in one month = the lower of the two; never under 1 and never over 30; the whole month =
  the full amount. The insurance wage of a part month always follows the days of the calendar.
- Run table and Excel: the group columns BASIC and ALLOWANCES hold the lines that carry a part of them (days before joining,
  annual leave, days before a salary change), so the short table adds up to gross. A line that is asked for as an item too stays
  in its group, as an allowance does. The column of one component (item BASIC, HOUSING) is without those lines; a file that shows it and not the line says
  so in a note.

## The days of annual leave (src/calc.rs, T-0280 S7)
- `day_rules.paid_leave_difference`, company and pay group; the run takes it at its opening and keeps it, the same way as `joiner_difference`. `IN_PAY` (built in): the leave is
  inside each fixed component. `OWN_LINES`: each component is without those days, and after the fixed lines come `PAID_LEAVE_BASIC` and one
  `PAID_LEAVE_ALLOWANCE` per allowance, above zero; `of_code` names the component. Lines only: no total moves by a halala.
- Which days: approved requests of the type `annual` at full pay, calendar days, inside the month and the employment
  (`leave::payroll::annual_paid_days_x100`); a half-day request counts half (`quantity_x100`). Sick, unpaid and other paid leave never.
- How much: the monthly amount x days / the day divisor, the wage of a day that an absent day costs, never more than what the month
  pays of the component; all of it when he was on leave every day of his employment in the month. The rest stays with the component.
- A component worked out by a formula keeps its one line, as for a joiner.
- The split is no pay: a leave approved after the calculation is not read as a change of the run (`inputs::pay`), so a run that was sent or
  approved can be locked, and its payslips show the leave as it was known when they were calculated. A correction of a closed payslip
  keeps its split, and drops days that were taken back since.
- Readers of lines: as for the days before joining, `PayLine::component()`; `calc::is_part_of_component` is true for both.

## A salary change inside the month (src/earlier_pay.rs, src/calc.rs, T-0280 S7)
- `day_rules.salary_change_in_month`, company and pay group, kept by the run. `WHOLE_MONTH` (built in): the whole month is paid by what is
  in force on his last paid day. `FROM_ITS_DAY`: that pay stays on the fixed lines, and the days before the change are put right on lines of
  their own: `SALARY_CHANGE_BASIC` and one `SALARY_CHANGE_ALLOWANCE` per allowance (`of_code`), pay of those days less the new pay for them,
  by the same share of the month as a joiner's days. Below zero for a raise, above zero for a cut; an allowance that ended has only this line.
- A change is any day on which another pay starts: a salary change, another contract, a recurring allowance that starts or ends. Several in
  one month are several stretches of days on the same lines. The first stretch starts on the day he joined.
- An item by formula is worked out with the pay of each stretch.
- **Days taken off come from the lower pay first.** A run knows how many days are unpaid, not on which pay they fell. Absence, unpaid leave, missing
  punches, sick days without pay and days taken off by hand are counted together and laid on the days of the lowest wage first, then on the next;
  each costs the average of that, so together they never cost more than those days were paid. Minutes and sick days paid in part use the
  lowest wage, an item with a base of its own the lowest base. All of them together never take more than the fixed pay of the month (31 days);
  a month of 28 days keeps the same rest as one without a change, because a day costs at most a thirtieth (ADR-0018). The payslip says so in a note.
- **Overtime is paid at the days that give the most for an hour**, by hand too: the hour may be from any of them, and the law of its day is the least.
  `overtime` on the line holds the wages that were used. A formula reads the pay of his last day and has the law of every day as its floor.
- `facts.attendance.rates.stretches` keeps the days and their pay, so a day that changes later is priced as the month priced it, beside the
  unpaid days no sheet counts (`days_beside`: taken off by hand, sick without pay), which took the lower pay too (q1056-7). A correction
  that starts from what was paid cannot type days taken off in such a month (409 WAGE_UNKNOWN), and days added only while no correction
  stands, for only the payslip keeps the wages; the month calculated again can. The lines that stand say whether the month is such a one,
  so a raise that was saved after the month was closed counts too.
- Two contracts with days between them: the days of the first keep its pay; those without a contract are paid at the pay of the last day.
- The lines of annual leave (`paid_leave_difference` OWN_LINES) show the leave at the pay of his last day, also for leave days before the change: the
  total is right, only the split between salary and leave is moved (q1056-4).
- Days added by hand are paid at the highest pay of the month, also after a cut, as overtime is; whoever wants another amount types it. The
  wage of social insurance stays at the pay of his last day.
- Readers of lines: `PayLine::component()`, as for the days before joining.
- `facts.salary_changes` of the payslip says what each change was: its first day, the days before it, the full monthly wage and every part that
  moved, before and after; `days_without_contract` are beside both pays. The amounts are kept with the payslip. Who entered it is `recorded`: for
  each part the last one who entered THAT part for the day, with when, why and the history line, read from `contract_pay_changes` when one payslip of a run is read.
  It is never stored and never told to the employee himself; the reason and the line need `people.employee.read`. Only what was recorded
  before the run was calculated counts. An allowance added on its own or another contract has no author.

## One column per item (src/columns.rs, T-0180)
`GET /v1/payroll/runs/{id}/columns` (`payroll.run.read`): every code + kind on the stored payslips with its printed name, sum and
number of payslips. EARNING / DEDUCTION / EMPLOYER add up exactly to the run's totals.

**Groups (T-0235).** Each column carries `group`: FIXED_PAY (BASIC, HOUSING, OTHER, or a code only a recurring component can carry
that the company has in `payroll_pay_components` or that the payslip paid for the days of the month: `quantity` + DAYS, so a component
deleted since keeps its group), ADDITION (every other earning: codes of the calculation, `NAME_…`, listed entry types), DEDUCTION, EMPLOYER;
PAYMENT is only a band (net, payment method). `columns::Groups` is the one rule, also of the Excel file. `totals` (run) and `rows` (per
payslip) are sums of the same stored lines: `fixed_pay + additions = gross`, `gross − deductions = net`, exactly. A component given the
code of a listed entry type (e.g. BONUS) makes that whole column FIXED_PAY: the column is per code, not per line.

**Pay of earlier months (T-0278).** The calculation writes `column_part` (BASIC or ALLOWANCES) on a line EARLIER_MONTH_PAY or CORRECTION_ADDED that pays the basic
salary or one allowance. Such a code has up to three columns, keyed by code, kind and `part`: the two parts are in FIXED_PAY, the lines without a part stay in ADDITION
(the whole month on one line, DAYS_AND_HOURS, a correction by hand). CORRECTION_DEDUCTED stays a deduction. The mark is on the line and is never worked out at
reading: a payslip calculated before has none and keeps its columns, also in the files. Insurance, journal and bank file do not read it.

**Facts of a table row (T-0198).** The payslip list of a run carries `employees`: number, department, job title and payment method of the
people on that page, as recorded today (`people::payroll::row_facts`). `BANK_TRANSFER` = an IBAN is on file, `NO_BANK_ACCOUNT` = none;
nothing else is known about how a person is paid. Never a bank number.

**In the run, cost, one calculation (T-0278 S0).** `rows[].left_out` is the reason of `payroll_run_exclusions`; `totals_in_run` sums the rows without
one, so `totals_in_run` + the left-out rows = `totals`. The summary's `in_run` and `previous.in_run` are the same sums, and
`net_plus_employer` is their cost: net + the employer's share − the loans paid out with the run + the installments taken back (money lent and
returned is no cost, T-0280 s3w-12), calculated in one place (`RunGroupTotals::net_plus_employer`); a party to the approval without the payroll right gets neither. The payslips, the
left-out people and `calculated_at` are read by `one_calculation.rs`: `calculated_at` before and after the figures, again when it moved, 409 `run`
PAYROLL_BUSY after five attempts. Whoever reads figures of a run in several statements uses it.

**Filters of a group's people (T-0280 S6).** `GET …/pay-groups/{id}/members` takes the same filters as `/summary` (`run_people.rs`) under the names of that page
(`org_unit_id`, `work_location_id`, `nationality`, `employment_type`, `payment_method`, `business_unit_id`, `insurance`), before the count and the pages. An org unit,
work location or business unit the company does not have is 400. `insurance` asks only whether a registered wage is recorded, never how much. `not_movable` says why
`movable_from` is null. Both tell who leaves and when, so without `payroll.run.manage` and `people.employee.read` they are null and `month` ends with the next run.

**Notes, bank, part of the people, names of the month (T-0280 S5, migration 0141).**
- `src/run_notes.rs`: notes of the payroll team on a person in a run. Read by who reads the run, written, changed and deleted by who edits its
  amounts (`GroupRight::EditAmounts`), only while the run is open; gone with a deleted or skipped run. Nobody reaches the notes on himself (q1022-1). Never on a payslip, in a notice, a file or the
  audit log (which says who and on whom, not what). `rows[].note_count` of `/columns`.
- `with_bank` of the payslip list: code and name of the bank of the IBAN (`kernel::iban`), for company-wide `people.employee.read` only, as the masked
  number. Without the right the field is missing; null = asked, none known. No number is sent, so nothing is audited as an opening.
- `src/run_people.rs`: the filters of `/summary`. By the record of each person today, as the table; a payslip stores no department. A party to the
  approval without the payroll right gets 403 with a filter: the totals of few people are their pay. The group of an item is still judged over everybody.
- Names follow `facts.words` of the payslips (`payslips::words_of`, `payslip_pdf::name_then`) in `/columns`, `/summary`, their files, the reports and the
  lines of a correction (q1009-2). A new list of names beside payslips hands its words to `printed_names`.

- **Files** (`src/run_note_files.rs`): `GET …/runs/{id}/notes/xlsx` and `/notes/pdf`, for who reads the run, audited as `payroll.run.download_notes` with counts only. Without the notes on the caller himself, and the file says so.

## The salary table as Excel and PDF (src/run_table.rs, T-0201, T-0280 S5)
`POST …/table/pdf` takes the same body and shows the same cells (`run_table::prepare` is shared). `src/print_table.rs` with `print_table.typ` prints any wide table on A4 landscape: what does not
fit beside the employee follows in further parts, each with the employee, the headings and the total. At most 40,000 cells, else 400 `columns` TOO_MANY_TO_PRINT. Both files audit the ids
in rows of 500: one audit value takes 65,536 bytes.

`POST /v1/payroll/runs/{id}/table/xlsx` (`payroll.run.read`): the people and the columns on the screen, in their order, with the total of
those people. The browser names ids and columns only; every name and amount is read here. All or nothing: a person who is not in the run, an
item the run does not have or a table read before another calculation (`calculated_at`, 409 STALE) refuses the file.
- Amounts are number cells (halalas ÷ 100), text goes through `write_string` and is never a formula. Above the header: month, entity, whom the
  file covers, and that the amounts may still change while the run is not approved.
- `counts_in` is the rule of web `payrollModel.payslipColumns`, the heads are `col.*` / `facts.*` of the web: change both places.
- T-0235: a row of bands above the header (employee, fixed pay, additions, earnings for ALLOWANCES/GROSS, deductions, payment), one merged
  cell over each run of columns of one band; columns FIXED_PAY_TOTAL, ADDITIONS_TOTAL, GROSS, DEDUCTIONS_TOTAL. The header is one row lower.
- Countries: `people::countries`, generated from the list the web uses. One audit row `payroll.run.download_table` with the employees' ids and
  the columns, no amounts.
- **Loans by type** (`src/loan_columns.rs`): LOAN_INSTALLMENT, ADVANCE_RECOVERY and LOAN_PAYOUT are one line code for every loan type of their rule. `RunColumn.loan_types` and
  `RunRowTotals.loan_types` split them by the loans behind each payslip; the parts add up to the column and the cell, the part without a type is what no loan is on record for, with words of its own behind the name of the item. The file takes one
  part with `loan_type_id` or `loan_type_rest`. Nothing is stored: a type renamed later shows its new name here, the payslip keeps the old one.
- **Pay of earlier months**: an ITEM takes the `part` of its column. Without it the file has the lines without a part, never the whole code, so that no amount is in two columns.

## Payslips in one file (src/payslip_pdf.rs, T-0198)
`POST /v1/payroll/runs/{id}/payslips/pdf` (`payroll.run.read`): the payslips of chosen employees or of the whole run, by employee code, at
most `MAX_PAYSLIPS` (200). All or nothing. The single payslip uses the same layout and code. The page header repeats the draft
note, so every page of a run not locked yet says so. One audit row `payroll.payslip.download_many` with the employees' ids. Two
such files at a time on one server and one per company (`place`), else 429 `employee_ids: BUSY`. When the
layout grows, run the ignored test `the_longest_file_fits`.
Under an overtime line stand the four steps of the screen, from the stored `PayLine.overtime` (T-0218); a payslip without it prints
as before. If the explanations make a file too large, one sentence replaces them (`shorten_explanations`) and the file still comes out.

## Payslip files of a whole run (src/payslip_files.rs, T-0244 S4 follow-ups, migration 0107)
`POST …/payslips/pdf` with `Prefer: respond-async` + `Idempotency-Key` (no `employee_ids`): a queued operation
`payroll.run.payslip_files`. The worker makes one PDF per payslip as the member who asked (`payroll.run.read` checked again), keeps
each in `files` (`files::store_generated`: encrypted with the tenant key, CLEAN with scanner `generated`, owner type
`payroll_payslip_file`, owner id = the row's `owner_ref`) and records it in `payroll_payslip_files` with the run's `calculated_at`.
`GET /v1/operations/{id}/files` lists them (`payroll.run.read`); a file opens through the files link (10 minutes, one membership)
for a payroll reader while the run is as calculated then, and for the employee only his own file of a LOCKED run made while locked
(never from a trial run). Calculated again meanwhile: FAILED `run` RECALCULATED; afterwards the file is `current: false` and 409
RECALCULATED. Every file of an operation is removed `KEPT_DAYS` (7) after it was asked for (`payroll.run.payslip_files_expire`).

## Rules (src/calc.rs — pure, unit-tested)
- money: integer halalas; one exact fraction per line in `i128`, rounded half away from zero;
- fixed components = contract basic + housing + other + recurring components valid on the last paid day; pro rata
  `employed days / calendar days` for a part month;
- daily wage = monthly wage / 30 → absence days (attendance) and unpaid leave days (leave) deducted at it;
- half a day (T-0253 S2 part A): absence and unpaid leave are counted in hundredths of a day when a half-day leave is in the month
  (`DaysX100`: 50 = an unpaid half, 50 = the other half of a leave day he did not come for). The halves of the month are added first, then
  the line is `wage × hundredths / (divisor × 100)` with the one rounding: two unpaid halves are one day to the halala. A month of whole
  days is calculated and stored exactly as before: `days_x100` (facts) and `quantity_x100` (line) exist only when a half is there, and
  `absent_days` / `unpaid_leave_days` / `quantity` are then rounded down. A paid half changes nothing. **A day never costs more than
  its wage**: an unpaid half (21 667 of a 13 000 wage) and the absent other half of the SAME day (21 667) are two lines rounded on their
  own, 43 334 for a day of 43 333; the halves of the `n` such days of the month (`DaysX100::same_day_halves`) cost together at most
  `n` days rounded once, and the halala above it comes off the ABSENCE line (21 666 + 21 667), never off the leave line. Halves of
  different days are not capped.
  Read live only: a confirmed sheet still holds the day as a whole leave day (part B, migration 0123);
- sick days below full pay (Art. 117, `leave::payroll::sick_reduced_days`): line `SICK_LEAVE_REDUCED` per tier =
  daily wage × days × unpaid share (`rate_bp` 2500 or 10000), official holidays excepted; not earned for Art. 93;
- early leave and short hours: lines `EARLY_LEAVE`, `SHORT_HOURS` at the minute wage, only from a sheet whose policy says MINUTE_RATE; not earned
  for Art. 93. What the company chose nothing for, and every missing punch: counts in `facts` + warning `ATTENDANCE_NOT_PRICED`;
- no punch of any source by any employee of the run in the month (Saudi days) → attendance changes no pay (no absence,
  lateness, early leave, short hours) + warning `NO_ATTENDANCE_RECORDED`; unpaid leave and sick tiers still apply (T-0182);
- work days in a week come from the employee's lasting work pattern at the end of the month (own, else org unit, else company
  default; `attendance::book::work_days_per_week`); the company weekend only when he has no pattern (T-0218);
- minute wage = monthly wage / (30 × contract weekly hours × 60 / work days); late minutes above the monthly
  allowance deducted at it when `payroll.late_deduction = MINUTE_RATE` (default `NONE`); one day counts at most its own length;
- overtime (Art. 107): hourly wage + 50 % of the hourly basic wage, per entered minute. Hour = monthly wage / 30 / 8, or / the
  contract's day when shorter (`payroll.overtime_day_hours` = `EIGHT_OR_CONTRACT`, default); `CONTRACT` = always the contract's day.
  The line carries the calculation (`overtime`: rule, divisor, hourly wages, amount of one hour). A CALCULATED run priced with
  another rule, or before T-0218, reads as `needs_recalculation` (`src/overtime.rs`); a sent or approved run
  is refused at the lock when it would pay differently now (T-0219); locked runs keep their figures. Sources: `ai-workspace/knowledge/overtime-hourly-wage.md`;
- GOSI: contribution wage basic + housing within the regime's bounds, pro rata; regime derived from nationality and
  hire date (`SAUDI_LEGACY` / `SAUDI_NEW` from 2024-07-03 / `NON_SAUDI`). Seeded rates are the commonly published
  figures and are flagged `needs_verification` — verify against GOSI before production.
- GOSI of one person (T-0291, `gosi::of_person`): recorded as not registered = no share of either side; a Saudi pensioner who
  has reached the pension age of his law on the first day of the month (60 old law, 65 new) = only the employer's hazards share,
  at the `NON_SAUDI` rate; everything else, and everybody without a recorded fact = the usual shares. The payslip says
  `facts.gosi_basis` RECORDED or ASSUMED, and `facts.gosi_reduction` when a share is left out. A changed fact calculates nothing:
  the calculated open runs are marked (`time_locks.rs`), locked ones stay. The ages and the early pension are to be confirmed
  by counsel; until then the usual shares go on. Also ASSUMED: a citizen of another Gulf state, and a registered Saudi of pension
  age without a recorded case.
- A fact holds from its month (T-0291 S-A2, 0161): every way to pay reads a person through `people::payroll::employees_for_period`, which
  answers with the facts of the month asked for, so a correction or a reopening of January counts with those of January. A
  correction by the data of today says `insurance_fact_changed` when the shares differ and a fact does, not only the wage.
- The rates by branch (annuities, SANED, hazards): `GosiRate.branches`, for the ready versions from `gosi::ready_branches`, else as
  entered or null. The payslip keeps them (`facts.gosi_branches`) and `social_insurance.branches` splits the two shares it has:
  whole halalas rounded down, the branch with the highest rate (the first of equal ones) takes the rest. No share is counted from them.
- Another nationality, or another birth date of a Saudi, marks the calculated runs (`time_locks::RecordFollows`).
- The fixed monthly commission in the contribution wage (T-0291 S-E, 0169): a rate version says whether it counts
  (`GosiRate.counts_commission`), each law for itself; left out = as the version before. A ready version has no word on it
  (`carry_commission`): never read the column without it. `gosi::in_month` puts the amount entered for him into `GosiTerms.commission`, before the bounds and the days; the
  payslip keeps it in `facts.insurable_commission`. A commission typed into a run never counts (question for counsel). A version that
  changes what counts reaches no locked month (409 LOCKED_MONTH); other versions are taken from any day, as the page says.
- A new rate version marks the calculated runs it holds for `needs_recalculation` (`gosi::mark_runs`). Whatever calculates, checks or locks a
  run holds the rates of the company (`gosi::hold_rates`, a shared lock until commit); entering a version takes them alone and never
  waits: 409 PAYROLL_BUSY. A caller that calculates inside a savepoint takes them before it (`inputs::changed_since_calculation`): undoing
  a savepoint lets go of the locks taken in it. A rate of NON_SAUDI also marks the runs of pensioners it stands in for. So no version falls between the reading of a calculation and its commit, or beside a lock.
- The list of the employees and their social insurance (`insurance_people.rs`, T-0291 S-B, `GET /v1/payroll/insurance/people` and
  `/export`): what the next run of each employee's pay group will take. It has no rule of its own: the law, the rates and the doubts are
  `gosi::in_month`, the amounts `GosiTerms::contribution`, both also used by the calculation; `insurance_people_db.rs` compares every row
  with the payslip. A change of the insurance goes into those two, never into the list. Read: `payroll.run.read`, or a role in the pay
  group for its people; file: `payroll.run.export`, or a role that exports. One row per employee and group: who moves can be in the next
  run of both. In neither, he stands with the first month his group still owes him, only for who `knows_leavers`. A sent or approved run
  takes what its payslips say: `from_payslip`, and the remarks stay those of today's record. The age and the masked identity number only with `people.employee.read`
  for the whole company, the number audited as `people.personal.list_view`; the file as `payroll.insurance.export_people`, without the searched text.

## Boundaries
People data only through `people::payroll` (contracts, bank details) and `people::directory`; attendance through
`attendance::sheet::{pay_month, added_differences, corrected_month, versions_in_force, confirmations}`, `attendance::report::compute` and `attendance::punches::any_punch`; unpaid leave through `leave::payroll::unpaid_days`, sick tiers
through `leave::payroll::sick_reduced_days`; legal-entity header through
`tenancy::legal_entities::payroll_header`. The WPS file is returned, never sent; it carries IBANs and identity
numbers and is never logged (the audit row holds counts only).

## Run summary PDF and trial runs (src/summary_pdf.rs, src/trial.rs, T-0244 S9, migration 0104)
- `GET /v1/payroll/runs/{id}/summary/pdf?language=AR|EN` (`payroll.run.export`): the summary of `summary.rs` (read by the same
  `summary::build`, never a second sum) plus the people left out per reason (`exclusions::counts_by_reason`), typeset with
  `summary.typ`. Totals and counts only, no employee named. DRAFT banner while not locked, TRIAL banner on a trial run.
  Audited `payroll.run.export_summary` (format, language, status, is_trial), listed in `inputs::NO_INPUT_ACTIONS`.
- `POST /v1/payroll/trial-runs` (`payroll.run.manage`, body = `PayrollRunInput`): a DRAFT run with `is_trial`. Calculated and
  exported like any run; `review` refuses it (409 `status` TRIAL_RUN); only while no run of its pay group was ever locked
  (T-0250 S1, d852-4: judged per pay group; 409 `legal_entity_id` LIVE_RUN_LOCKED, at create and at calculate); takes the
  month of its group (delete it to make the live run);
  `list_own` / `get_own` never show its payslips. Trigger `payroll_runs_check_trial` (0104) is the second layer.
- No run is locked while a trial run of its pay group exists (409 `run` TRIAL_RUN_EXISTS, detail `trial_month:<YYYY-MM>`;
  trigger too, q821-2; per pay group since T-0250 S1, 0110). The S5 month order (`month_order::refuse_unclosed`) never counts a trial run; a trial run is never
  skipped (409 `status` TRIAL_RUN). Its payslip PDFs and the Excel table say TRIAL, not DRAFT.
- A trial run takes no entries (#829 B1): entries are stored on the run and are deleted with it, so an addition, deduction,
  overtime or day entry typed into it would never be paid. `runs::insert_entry` (one entry, bulk, Excel import) refuses it
  with 409 `status` TRIAL_RUN (`trial::refuse_entries`). No move can target a trial run: carries and corrections come from
  LOCKED runs only, and no run is locked while a trial run exists.

## Pay groups: who judges a month per group (src/pay_groups.rs, T-0250, migration 0110)
- ONE rule says which group pays an employee in a month: his latest membership row up to that month when it is of the
  run's legal entity, else the default group. It is judged at the RUN's month, never at today's date. In Rust:
  `pay_groups::employee_groups_at` (`employee_group_at` for one, `crew` for a run's people). In SQL, for a `payroll_runs`
  alias: the macro `pay_groups::run_pays!("<run alias>", "<employee expression>")`; for several legal entities at once
  `groups_of_people`, which the others go through. A new reader uses one of them and
  never compares `legal_entity_id` alone.
- Per group today: the month order, skip and trial (`month_order`, `trial`), who a run pays (`crew`), a hold's last sent
  month and next open run in release (`holds`, #852 B1), an untied carried salary (`carry::going_with`, payments
  `home_join!`, open payments `with_month`: it goes with, is shown on and is sent back by the next open run of the
  employee's own group only, q852-1), an attendance difference's passed month (`attendance_difference::passed_months`:
  the run of the group that held him in the month HR chose, q852-4).
- Still per legal entity (T-0116): holds `create` MONTH_SENT and `mark_stale` (q852-2), `time_locks` and `reopen`
  (q852-3, over-strict), `carry::next_start` (LEAVES_BEFORE / NO_OPEN_RUN look at any group's open run: over-strict, or
  the salary comes back NOT_IN_RUN with a notice).
- "Moved from another group" in the payslips of a run (`moved_from_group`, T-0280 S5) reads his latest payslip in an earlier
  LOCKED run. An earlier month that is open or was reopened does not count, so until it is locked (again) the sign can name an
  older group, or be missing.
- A group is turned off only under the month-order lock of its legal entity (`update`), and everything that puts a
  person or a run into a group decides `active` again under that lock (`refuse_turned_off` in `place`,
  `runs::create_for`, `trial::create_for`; q852-5). Turning off is refused 409 `active` HAS_MEMBERS (somebody is placed
  from this month on), GROUP_HAS_UNRUN_MONTHS (a past member month without a live run), OPEN_RUN.
- The month check and the month state (`month.rs`) show the default group's run. Both carry `unrun_pay_group_months`:
  the groups that have somebody placed for a month up to the asked one and no live run of it, with the oldest such month
  (`pay_groups::unrun_months`, q852-6). Optional in the contract; empty when nobody was ever placed.

## Approvers and managers of a pay group (src/pay_group_people.rs, src/group_rights.rs, T-0250 S3, migration 0127)
- **Approvers.** `own_approval` off = the company's payroll path, never "no approval"; the list is kept. On = `runs::review` sends the
  run on the chain bound to the group (approvals `submit_in_bound`). The request holds a copy of the steps: a run already sent keeps
  its approvers; a returned or reopened run is sent on the chain of that day. Steps have no time limit. An approver who left, or who
  sent the run: his step goes to an HR admin, else the owner, with a line in the history (the engine's rule).
- **Managers.** One role per member and group. The rights of a role are `GroupRole::rights`, the only table; the page reads it too.
- **How a right is checked.** Never `caller.require` alone where a run or a group is known: `group_rights::on_run` / `on_group`. They
  ask the company-wide permission first, then the role in that group. Everything still on `caller.require` is closed to managers, on
  purpose where it reaches past one group: reopen, delete, skip, next-salary carry, holds, corrections, pay components, members and
  names of groups, the month of a legal entity.
- **Who gives a role:** `platform.role.assign`, and holding for the whole company each right of the role given or taken.
- **Attendance reviewer** (T-0288 S2b, migration 0168): one member who reviews and confirms the attendance sheets of the group, beside whoever has the permissions. He counts only for a month in which the group has a sheet of its own. Whoever names him may assign roles and holds for the whole company what he gets (`REVIEWER_GIVES`).
- All cards share `people_version`: a stale `expected_version` is 409 STALE_VERSION.

## The days a run counts (src/windows.rs, T-0288 S1, migration 0154)
- **The rule stands in one place** (`Ends::window`): from the day after the last day the run before counted, to the cut-off day of the group in the run's month, or the day set by hand for it. No cut-off = the calendar month.
- **The salary is always that of the calendar month.** These follow the window: absence, late, early-leave and short minutes, missing punches, overtime of the sheet, unpaid leave, reduced sick days. Annual leave on lines of its own (`PAID_LEAVE_*`) splits the pay of the month and has the days of the month. Whoever reads attendance or leave for a run asks `PeopleWindows`, never `period_start` and `period_end`.
- **Each person has his own first day** (`of_people`): the day after the last run that covered him, in whatever group. A run that was ever locked reads the days its payslips kept.
- **Stored on the run when it is opened** (`store`, also for trial runs) and never changed once it was sent or locked. NULL = the calendar month, also when a cut-off gives exactly that.
- **A day before the month has the price of its own pay** (`EmployeeMonth::days_before`, `earlier_pay::of_days_before`): where the pay was another one then, its absence, leave, sick days and minutes are counted apart and priced with it, in one line with the rest. The divisor, the hours of the day and the day rules stay those of the month. The free late minutes go to the days in their order; overtime takes the higher of the pays, as in a month whose pay changed. The payslip keeps the pay (`rates.before_month`), and a day that changes later is priced from there.
- **Two groups, one person** (`refuse_counted_after`): a month cannot end on another day than the one before his next month began, when another group counted that one in a sent or locked run: 409 NEXT_MONTH_COUNTED, when the run is opened and when its last day is set by hand.
- **At most the salary:** with other days than the month's, the lines of pay not earned never take more than the fixed pay of the month (`EmployeeMonth::within_the_salary`). The rest is `window.not_taken` with the warning ATTENDANCE_OVER_SALARY; nothing carries it on.
- **Locks of past days** (`time_locks`) read `counted_from`, `window_from` and `window_to`; for a person only the run of his own group closes a day (`locked_of`, `runs_of_leave`); the attendance sheet and the months of loans stay on the calendar month.
- **Not counted yet**, said by ATTENDANCE_DAYS_NOT_COUNTED and `window.not_counted`: the days between the last run that counted him and this one when a month had no run or was skipped (`between`; never counted by themselves, and only where a cut-off day is at work), and a leaver's days after his last cut-off (S3).
- **The confirmed sheet** (src/sheet_places.rs, S2, migration 0163): a group whose days are not the calendar month has its own sheet with these days, whatever it takes attendance from. `sheet_places::of_month` tells attendance who
  stands on which sheet, from the same windows; the run reads only the sheet of its group and names it, its days and who can confirm it. A cut-off day or a day by hand is refused (SHEET_CONFIRMED) while a sheet with these days is confirmed.

## Settings of a pay group (src/pay_group_settings.rs, T-0280 S1, migration 0128)
- `GET / PUT /v1/payroll/pay-groups/{id}/settings`: pay day, attendance source, sharing of the payslips. A PUT replaces all of them at
  the `version` read. Untouched = the behaviour before. Right to change: as the calculation settings, or PAYROLL_ADMIN of the group.
- **Sharing.** One rule for every door of the employee: `shown_to_employees` (one payslip, its PDF, receipt, file) and the same words in the
  query of `payslips::list_own`. A new door for employees asks it too. On / off is read live; the first day is written on the run in the
  lock statement (`payslips_shared_from`, NULL = from the lock on), so a later choice hides nothing that was shown.
- **The notice** comes at the lock, or by the job `payroll.run.share_payslips` at 09:00 Saudi time of the day. The job sends nothing when
  the run was reopened, locked for another day, or is no longer shared. E-mail off = `Notice::by_email(false)`: neither the collector
  nor the digest takes it. The mail holds a count, fixed words and a link, never an amount or the payslip (alerts E1).
- Whether his salary arrived is asked and reminded only for a payslip he can open, and asked when it opens (`receipts::tell_paid`,
  `ask_when_shown`, `unanswered`). A notice that would point to a payslip he cannot open carries `state` ASK_HR and sends him to HR.
- **Attendance source.** Ask `attendance_month::source_of_run` where a run is known, `source_of_month` where only a group and a month are;
  never `company_source` alone. A run opened while its group states nothing follows the company's setting live, as before 0128.
- **Pay day** (`pay_date` of a run): the group's day in the run's own month, the last day in a shorter month. Display, and what the web
  proposes as the date of the bank file; `wps` still takes today when no date is sent. No amount reads it.
- **Day bases:** DAYS_30, CALENDAR_DAYS, DAYS_24 and DAYS_26 (`OFFERED_DAY_BASES`, T-0286).

## Calculation settings per pay group (src/calculation_settings.rs, T-0251 S1, migration 0114)
- Two settings, the day rules of a run (`calc::DayRules`): `day_basis` (DAYS_30 built in / CALENDAR_DAYS / DAYS_24 / DAYS_26: what the
  monthly wage is divided by for the wage of a day) and `proration` (CALENDAR_DAYS built in / DAY_BASIS: how a month
  worked in part is paid). The built-in values are the behaviour before the settings, so nothing changes for a company
  that never opens them.
- Third setting (T-0278 S7, migration 0126): `joiner_difference`, how a payslip shows the days before joining (next section). It
  changes no net. The third `proration`, DAYS_BEFORE_JOINING, is known and calculated but not offered (ADR-0018);
  `proration_choices[]` of the answer says for each value in which months it pays less than the days of the calendar: none since
  T-0286, where the calculation raises such a month to its calendar share (`PaidPart::of`).
- Fourth setting (T-0280 S7, migration 0149): `paid_leave_difference`, the days of annual leave on lines of their own (section "The days of
  annual leave"). It changes no net either.
- Fifth setting (T-0280 S7, migration 0151): `salary_change_in_month`, what the days before a salary change inside the month are paid
  (section "A salary change inside the month"). It changes what is paid.
- `PUT` replaces every value of the scope: a client sends all the values that were stated, else the missing one is inherited again.
- Scopes: the company default (`pay_group_id` NULL) and one pay group, one row each in `payroll_calculation_settings`. A
  value not stated is inherited: group -> company -> built in. `GET` / `PUT /v1/payroll/calculation-settings` and
  `/v1/payroll/pay-groups/{pay_group_id}/calculation-settings` (`payroll.run.read` / `payroll.component.manage`); the
  answer marks what is inherited and lists the values that can be chosen. Audited `payroll.calculation_setting.update`
  with the old and the new value.
- A run takes the values of its group when it is opened (triggers `payroll_runs_take_settings` / `_keep_settings`; shown as
  `PayrollRun.day_rules`). **Day basis and part month follow a change while the run is DRAFT or CALCULATED and was never locked**
  (T-0286, migration 0164): `set` gives them to a draft at once and marks a calculated run, and the calculation takes what is in
  force (`runs::months_of`) and writes it. A run sent, approved, locked or reopened keeps its own, and every run keeps the other three
  settings. `open_runs` of the answer names the runs a change reaches; `expected_version` refuses a change of a page that is behind.
- What follows the day basis (`calc::DayPrice`, T-0286), for the full wage: a day taken off (absence, unpaid leave, the unpaid share
  of sick days, days taken off by hand) and the minute wage (late, early leave, short hours) divide by the basis, **at least 30**; a
  day added and the hour of overtime divide by the basis, **at most 30**. A base of an item's own divides by the basis itself, and
  the line is then held to the law (`item_base::at_its_base`). What never follows it: the least an overtime hour may pay
  (`calc::least_overtime`, 1 / 30), the Art. 70 penalty cap, and the GOSI wage of a part month (always by the days of the month).
- The places outside `calculate` read the rules of their run too: `corrections` (`DayWages`), `sick_review::right_amount`,
  `attendance_difference` (`Taken::month`) and the payslip's `work_days.day_divisor`.
- **The built-in rules never move:** `src/saved_amounts.rs` holds some 700 months calculated with the code before T-0286.
- A run with another basis than 30 (`DayRules::chosen`) never takes more for the unpaid days of a month together than its days are
  paid; for everybody else that is the open row q953-2.
- Overtime follows the basis by our own reading; the reference's figure is not confirmed. The one line to change: `DayPrice::added`
  where the hour of overtime is priced.
- Part month BY_PARTS (T-0287, migration 0165): the worked days, by the calendar or of 24, 26 or 30 (`calc::WorkedDays`), at the wage of a
  day of the day basis, raised to the days of the calendar and never above the wage (`PaidPart::of`). They belong to the scope that
  states the proration. Refused with a day basis of 24 or 26 (400 PAIR_NOT_OFFERED): how a joiner is counted then is not known.
  `preview` gives examples before saving, by the shares the run uses. Leave days counted apart are not built: no leave settlement yet.
- Offered today: every day basis, and the part month by the calendar or BY_PARTS (`OFFERED_PRORATIONS`; another value = 400
  NOT_OFFERED). A basis of the real working days of the month is not built: it needs the law check and a source for those days.
