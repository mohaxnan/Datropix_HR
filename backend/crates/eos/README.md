# eos (layer 3, module `eos`) — T-0122

End-of-service settlements per Saudi Labour Law, as DATA-driven rules.

- **Rules** (`eos_rules`, `GET/POST /v1/eos/rules`): one effective-dated jsonb version per tenant, seeded on
  first use from `rules::default_rules()` and flagged `needs_verification`:
  - Art. 84: ½ month's wage per year for the first 5 years, 1 month per later year, partial years pro rata
    by days (`days_per_year` 365);
  - Art. 85 resignation fractions: < 2 y → 0, 2–5 y → 1/3, 5–10 y → 2/3, ≥ 10 y → full;
  - award policy per termination type: CONTRACT_END, EMPLOYER_TERMINATION, ART_81_EMPLOYEE_EXIT, RETIREMENT,
    DEATH, FORCE_MAJEURE, and since T-0152 RESIGNATION_ART_87, ART_77_UNLAWFUL, MUTUAL_AGREEMENT, CLOSURE → FULL;
    ART_80_DISMISSAL, PROBATION → NONE; RESIGNATION → RESIGNATION_TIERS (`TerminationType::default_policy`). A
    version stored before a type existed is completed with that policy when read and flagged `needs_verification`;
  - wage base = the last contract's BASIC + HOUSING + OTHER, the actual wage (configurable `wage_components`) and always every
    recurring allowance of the employee valid on the last working day (`wage::last_wages`, shared with the liability report; T-0280 S4a).
    An amount with a formula, housing too, counts what it gives for a full month (`payroll::full_month`); one that cannot be worked out
    stops the sending (FORMULA_STOPPED), and so does a last day that no contract covers (NO_CONTRACT). Once sent, a settlement
    keeps the formulas it was calculated with (ADR-0018, point 7); only another amount entered sends it back to DRAFT;
  - Art. 111 leave encashment: unused ANNUAL balance on the last working day × (BASIC + HOUSING + OTHER) / 30
    (configurable `leave_wage_components`, `leave_days_per_month`).
  - **A new version may give more than the law, never less** (T-0290, `EosRules::below_legal_minimum`): 400 BELOW_LEGAL_MINIMUM
    at each value, its article in the message. The company's award is compared with the law's (a year of 365 days) after any number of days, its
    resignation parts on every day where one of the two changes. A version saved before the check is never changed: it stays in
    force, `GET /v1/eos/rules` names what is below (`below_law`), and settlements keep the version they were calculated with.
    A draft under such a version says RULES_BELOW_LAW (`rules_below_law`: value and article) and is not sent (409 `rules`) until a
    lawful version starts later than that one and on or before the last working day. When that version starts on the last working
    day itself, that version is corrected for its own day (two never start on one day). One calculated before
    the check says it when it is read, until it is confirmed; the liability report names the same values (`below_law`).
  - **A version is corrected for its own day** (T-0290, `rule_versions`, table `eos_rule_corrections`, migration 0160): `POST /v1/eos/rules` with
    `replaces_id` and a reason. The newest correction of the day is in force; the version and earlier corrections stay readable, and
    `used_by` counts the settlements calculated with each. A draft takes the correction at its next calculation. One already sent, confirmed
    or paid keeps its version (`rules_version_id`) and its amounts; until it is confirmed it says RULES_CORRECTED. To take the correction
    its approval is rejected or withdrawn: it is a draft then (a request that is only returned stays sent). `above_law` names what in a version gives more than the law.
- **Settlement** (`/v1/eos/settlements`): DRAFT (calculated: award, leave encashment, outstanding loans
  deducted) → recalculate → submit (recalculated, then approvals type `eos_settlement`, default chain OWNER)
  → the decision job: APPROVED = CONFIRMED + loans settled by EOS; rejected / cancelled → DRAFT. A DRAFT can
  be CANCELLED. End of service stays MANUAL: the system only drafts, a person confirms.
- **Document** (`GET …/{id}/document`): the data of the printable settlement (names, entity, lines); the web
  renders the PDF.

Data comes only through `people::payroll` (contract), `leave::payroll::annual_available_x100` and
`loans::settlement`.

## Exit cases (T-0152 slice 1, migration 0074)

- `exit_rules` (pure): the 13 legal reasons (who may end it, the articles, who owes notice, the settlement type),
  notice (Art. 75: 30 days from the employee, 60 from the employer, none on a fixed term; a longer contract
  notice), shortfall (Art. 76), payment deadline (Art. 88), resignation dates (Art. 79 bis), the input and
  confirmation checks and the warnings. Every open legal question (Q-E1..Q-E5) is one named constant there.
- `exit_cases` (`/v1/eos/exit-cases`, `/v1/people/employees/{id}/exit-case`; `eos.exit.read`, `eos.exit.manage`):
  create / list / get / patch / confirm / cancel; one open case per employee; confirm makes the settlement DRAFT
  with the reason's type and `exit_case_id` (or takes over the employee's open DRAFT), refuses the company's only
  owner (409 LAST_ADMIN) and an Art. 80 dismissal without the objection date; a moved last day recalculates the
  DRAFT; cancel cancels the DRAFT. History in `exit_case_events`, free texts never in history, audit or logs.
  Confirm, and the cancel of a confirmed case, publish `record.state_changed` for the settlement (`EXIT_CONFIRMED` /
  `EXIT_CANCELLED` + `cancelled`, `source_ref` = the case, `employee_id` = the leaver) in the same transaction: the tasks
  module opens the exit plan that fits the leaver and ends its open tasks on a cancel (T-0258). This crate knows no plan.
- `exit_list` (`GET /v1/eos/exit-cases`): search, filters, counts and order. Only the list says `business_unit`, `pay_group` (the
  group of the month of his last working day, `payroll::for_settlement::pay_groups_on`) and `overdue` (open, past
  `exit_rules::due_by`, no confirmed settlement that is paid, has nothing to pay, or by which he owes). Order by progress: the API
  asks `exit_list::ids`, then the tasks module, and hands the numbers in, so this crate still knows no task.
- Later slices: notice / Art. 77 lines and the payment record (S2), clearance gate (S3), access and handover on the
  last day (S4), leaver sheet (S5).

## Resignation requests (T-0257 slice 1, migration 0115)

- `resignations` (`/v1/me/resignation-requests`, `/v1/eos/resignation-requests`, `/v1/eos/resignation-settings`):
  the employee asks for himself with a proposed last working day and a reason; it is an approvals request of the
  built-in type `resignation` (module `exit`, not money). The notice figures of `exit_rules::notice` are stored and
  sent as facts: information for the approver, never a refusal. One PENDING request per employee, none while he has
  an open exit case. He withdraws until the final approval (`approvals::requests::withdraw_in`), whatever the
  type's cancel setting. The note is shown on the one request to him and to who holds `eos.exit.read`; it is never in
  a list, a fact, the audit, a log or the case history. The reason code stays on the request as well and is not a fact:
  a chain condition on `request.reason_code` is refused (`approvals::fact_catalog`), so no path tells the reason.
- **No approver is named.** `approvals::config::ensure_optional_builtin_type` writes the type switched off and
  without a chain; the company enables it and gives it a chain in its approvals settings. `resignation-settings`
  says where it stands.
- `resignation_decision` (worker job `eos.resignation.decided`): APPROVED opens one DRAFT exit case (RESIGNATION by
  the employee, notice date = request day) and ties it to the request (`resignation_requests.exit_case_id`,
  `ExitCase.resignation_request_id`); an employee who got an open case meanwhile gets none (`case_problem`
  OPEN_CASE). Idempotent: the row is locked and leaves PENDING with the case.
- Not yet: the screen, a request sent by HR for somebody else, papers, a company list of reasons, telling HR that a
  case was opened.

## Months still owed from before (T-0280 S7, q1086-1, -7, -8; payroll's migration 0167)

- `earlier_months`: a leaver who joined in a month whose payroll run was locked without him is named by `owed_months` of his settlement
  (`payroll::late_joiners::owed_to`), however long ago. Sending is refused while nobody decided about one (409 EARLIER_MONTH_UNDECIDED);
  confirming (`EarlierMonthsGuard` at the last step, and the decision job again) and paying also while a run is to pay it and none did
  (EARLIER_MONTH_NOT_PAID). Paying also while the run that pays it is sent but not locked (EARLIER_MONTH_RUN_NOT_LOCKED). A settlement
  already paid asks nothing.
- The way out: `PUT …/earlier-months/{month}` with a reason: PAID_OUTSIDE until it is paid, or IN_SETTLEMENT with an addition of the draft.
  Payroll keeps it. Deleting the addition or cancelling the settlement (the exit case too) opens the month again in the same transaction.
  Once it was sent, a month its addition pays stays so. What a cancelled settlement said was paid outside is shown by the next one, which
  can answer anew. An answer names what it replaces (`replaces`: an answer, or the decision that a run pays the month); when something
  else stands it is refused (409 ANSWERED_MEANWHILE), and the same answer of the same person again stores nothing.
- An addition lower than what runs were to pay for its months: EARLIER_MONTH_PAID_LESS, with both amounts in `answered_months`, and a fact
  in the approval request beside the number of months answered either way. `payroll_late_joiners.amount` of IN_SETTLEMENT is the whole
  addition when it was answered: never add it up or show it as the pay of the month, read the addition (q0167-3).
- Whoever answers had a hand in the settlement: he does not approve it.

## Attendance that no run settles any more (T-0288 S2d, `open_attendance`)

- Read anew with the settlement in every state, also once it is paid, and it stops nothing. A monthly sheet that is open although his run was sent without it:
  PAID_WITHOUT_SHEET with `unconfirmed_sheets`, without an amount, for nobody knows yet what it says. Changed days that neither
  a run nor the settlement has: ATTENDANCE_DIFFERENCES_OPEN with what they are worth and the overtime that waits (`attendance_differences`).

- Business trips (q1128-3): `unpaid_trips` names the approved ones that neither a run nor this settlement pays, with their days;
  BUSINESS_TRIPS_UNPAID while there is one. HR takes them in (next section). The trip item typed by hand still stands for every trip that
  began up to the last working day: no run takes them (`leavers::settled_by_hand`, q1150-1), the warning stays while it is not exactly their
  sum, and BUSINESS_TRIP_BY_HAND says that a run carries one too, or that the item is more than the trips that are left. A trip that was paid outside payroll (0180) is not among them.
- Flight tickets (q1151-3) the same way: `unpaid_tickets` with their year, FLIGHT_TICKETS_UNPAID, FLIGHT_TICKET_BY_HAND. They count from 1 January of
  their year, or from the day he asked when that is later: a settlement he had before he came back does not pay what he asked for since.

## The settlement pays approved trips and tickets (T-0290, q1150-3, `settlement_requests`, migration 0181)

- `POST …/requests` makes an addition of each: the ready item, the approved amount, and a row in `eos_settlement_requests` that names the
  request. HR asks for it, for a draft can be made months ahead. Net, document and approval treat it as any addition.
- One request stands in one settlement that is not cancelled (unique index). No run takes it (`Leavers::requests_in_settlement`), a run that
  was never locked lets it go at its next calculation and is not sent before, and nobody cancels the request (409 IN_SETTLEMENT; he himself
  is not told). Refused when its run is locked or ever was.
- Free again when the addition is deleted or the settlement cancelled (trigger). Its amount is not changed here (409 FROM_REQUEST).
- Lock order: the settlement, the runs that carry one, the requests (trips, then tickets), then what the recalculation takes.
- **The payout way** of an addition starts as the one of its item in his pay group; HR may choose the other. OUTSIDE_RUN is recorded and in no
  total: `additions_outside_total`, fact `settlement_additions_outside`. The trip and ticket items are outside until the company states
  something else. That it was handed over is recorded nowhere yet.

## The settlement pays the last salary (T-0290 S-F1, `last_salary`; payroll's migration 0176)

- `salary_months`: each month up to the last working day that no run paid, with the lines of a payslip, and the months a run keeps or paid too
  long. Which and how much is `payroll::last_salary`; here are the decision, the refusals, the warnings and the facts of the approval.
- HR leaves a month out with a reason (then a run pays it) or pays one that was skipped. A month with a `problem` stops the sending.
- No approved trip or ticket is in these months (q1138-9). As soon as one month counts, `unpaid_trips` and `unpaid_tickets` name every one that
  began up to the last day, also one the open run of that month carries, and they stay named
  after the sending and the confirmation. HR takes them while it is a draft (q1181-2): after that only the warning is left, also in the answer of the sending. A month that is
  left out gives its trips back to the run; one that was taken stays taken. Their item typed by hand into the run of a month is paid with the month: BUSINESS_TRIP_BY_HAND / FLIGHT_TICKET_BY_HAND.
- His loans are not in these months, for the settlement takes them whole; but an instalment keeps its room under the limits of the month.
- Sending holds the open runs, calculates again (409 SALARY_CHANGED when the draft says something else) and claims the days. The approval
  calculates once more: another amount sends the settlement back, else the penalties and custody charges in it count as deducted.
- PAID_TOO_LONG is only what a locked run paid. A run that was sent has paid nobody: SENT_RUN_TOO_LONG, return it, deduct nothing.
- SALARY_PART_BY_HAND, SALARY_DEDUCTIONS_LEFT and SALARY_BANK_FILE_EXPORTED only tell HR what nobody does for him afterwards; they stop nothing.
- Reading a settlement calculates no month: its warnings are those of the last calculation.

## The settlement takes the attendance differences (T-0290, `settlement_differences`; payroll's migration 0174)

- `attendance_lines`: one line for each changed day of a closed month that no run has, once no later run covers him, with day, cause, state
  and signed amount. Which and how much is `payroll::settlement_differences`; here are the choice, the refusals and the facts of the approval.
- Both directions are taken unless HR leaves a day out with a reason (`PUT …/attendance-differences/{id}`). Overtime that waits needs an
  answer first. Without a price, or overtime that its month paid by hand: a warning. "Do not take back" holds here too; HR cannot override it.
- Against him neither a consent nor the half of the wage is asked for, as for loans and custody (Q26 is open). So nobody sends such a line
  unseen: one that is new or takes more than the draft showed gives 409 ATTENDANCE_LINES_CHANGED.
- Once: sending holds his sheets, then the runs that are not locked, prices again and claims. At the approval the days are priced again; one
  that moved sends it back to DRAFT. Confirmed, each gets its final decision on its sheet. Draft again or cancelled: runs and sheets have them.
- Whoever chose does not approve. A settlement sent before this release is confirmed as it was sent.
- Only what was taken is given back (q1142-8): a day that HR had added to a salary and that is left out or not taken back counts as nothing when
  the same day changes again, in this settlement and after it. Each amount is what the day adds to those before it that are taken.
- Known limit: a raise for the past that is entered after the confirmation does not price such a day again.
- Release: api and worker both on it before a settlement with differences is sent.

## What the company states about settlements (T-0290 S-C, migration 0156)

- `settlement_settings` (`GET/PUT /v1/eos/settlement-settings`, `PUT …/groups/{pay_group_id}`; read `eos.settlement.read`,
  change `eos.rule.manage`, audited, `expected_version`): two switches (a confirmed attendance sheet is a condition of the
  final / the leave settlement), the least days of leave for leave pay in advance, and per pay group what leave pay is
  counted on.
- The condition of the final settlement is in force (next section). The others are **stored only**: `not_in_effect` in every answer says
  which. The slice that gives a setting its effect takes it out of `NOT_IN_EFFECT`.
- The least days never decide what is paid at the end of service: unused leave is owed whatever its length (Art. 111;
  `tests/settlement_settings_db.rs` proves it with the largest minimum).
- Leave pay is counted on the full wage unless a group states otherwise (Art. 109). The basic salary alone is refused. A
  choice that leaves out an allowance somebody has is saved and marked (`below_full_wage`, `left_out[].held`) until a lawyer answered whether it
  may be paid. Allowances are named by item code: HOUSING and OTHER of the contract have no row of their own.

## The attendance sheet of a settlement (T-0290 S-SHEET, migration 0170; T-0326, migration 0190)

- `settlement_sheets` (`…/settlements/{id}/attendance-sheet`, table `eos_settlement_sheets`): the last days of a leaver, decided by whoever
  confirms attendance. Two ways out, and after either the settlement goes on: **confirmed**, the last salary counts what these days add and take;
  **dismissed** with a reason, nothing of them counts. It is a record of the settlement and confirms no day for a payroll run.
- What is left out is kept (`left_out`: days and minutes, no amount) and said in every state of the settlement (ATTENDANCE_LEFT_OUT). Overtime
  in no amount is said too (`overtime_unpaid_minutes`, ATTENDANCE_OVERTIME_UNPAID): the receipt must not say that he got everything. Who
  dismisses says that he saw it. To have it counted, ask for the sheet again while the settlement is a draft and have it confirmed. An addition
  typed by hand is not linked to it. Once the settlement is confirmed no run and no payslip correction counts it.
- **The dismissal stands** while its digests do: a decided day that a confirmed monthly sheet has by now is no change (`Stored::differs`). So a
  monthly confirmation after it moves nothing in the last salary, and a later change of such a day is a difference for nobody: no line, no
  warning, not on payroll's list (`days_left_out`). One that a run paid is a difference as ever (q1200-4).
- `attendance_source` tells the page what confirming does: only with CONFIRMED_SHEET it accepts the overtime nobody answered.
- Asked for by HR, or by the system while `final_needs_sheet` is on: when a settlement is made, when a recalculation finds days that fit no
  decision, and, when the condition is turned on, for the drafts that exist (`settlement_sheet_job`, 25 a run, repeatable).
- The days come from `payroll::for_settlement::unreviewed_days`: up to the last working day, those no confirmed monthly sheet has (of the
  group or of the legal entity) and no locked run paid. None = nothing to review. A sheet that waits for its approval is not confirmed, one
  that did not know him covers nothing of his, and a run locked before its last day paid only the days before the lock.
- Warnings ATTENDANCE_SHEET_MISSING and ATTENDANCE_SHEET_CHANGED; with the company's condition on, each refuses sending (409). After that a
  changed day takes nothing back: the settlement says it until it is paid.
- Who decides: `time.sheet.confirm` over the person, or the attendance reviewer his pay group names. Never his own days, and not whoever asked or
  whose change made the system ask (PREPARED_THE_SHEET), the account owner excepted. When nobody else can (NO_SHEET_REVIEWER), the request is
  handed to one member who may read the leaver's attendance. Whoever dismissed does not approve the settlement (`settlement_makers`).
- `settlement_sheet_list` (`GET /v1/eos/settlement-sheets`): one row per settlement; readers of settlements see all, a reviewer those he reaches.
- A dismissal from before 0190 kept no days and meant "not now": it shows as NOT_ASKED.

## The list and its file (T-0290 S-D, migration 0157)

- `settlement_list` (`GET /v1/eos/settlements`, `eos.settlement.read`): search, filters, order, `total`. Who matches comes from
  `people::insights::ids_among`, in the order of the employee numbers; the rest is one statement. A cursor is the sort key and
  the id of the last row, so it belongs to the same filters and order.
- `GET /v1/eos/settlements/xlsx` (`reports::settlement_list`, `eos.settlement.export` beside the right to read): the same rows,
  at most 5000, audited.
- Overdue (`is_overdue`, and the same rule in SQL): past `due_by`, something owed, no live payment, not cancelled. Without an
  exit case there is no `due_by`, so never overdue.
- Every settlement names its employee, who recorded and took back payments, and `payment_methods`, the ways it may be paid in.

## Settlement exit lines and the payment record (T-0152 slice 2, migration 0118)

- `exit_lines` (pure): one notice day = 1/30 of the actual wage (BASIC + HOUSING + OTHER, `EXIT_WAGE_COMPONENTS`, and the recurring allowances);
  the Art. 77 compensation = the amount the contract fixes when HR typed it, else 15 days' wage per year of service
  (indefinite) or the wage of the rest of the term (fixed term: calendar months × 30 + days), at least two months' wage.
- The settlement of an exit case carries `notice_pay` (line NOTICE_PAY: the days the employer did not give),
  `notice_owed` (line NOTICE_OWED: the days the worker did not keep) and `compensation` (line ART_77_COMPENSATION,
  type ART_77_UNLAWFUL). net = award + leave + notice pay + compensation − loans − custody − notice owed (CHECK).
  Every line keeps the wage and the days it used (`wage_base`, `quantity`, `rate`); `exit` keeps what was read of the
  case and `due_by` is the Art. 88 deadline (last day + 7, + 14 when the worker ended it).
- Two things wait for a person (`PUT …/{id}/exit-lines`, `eos.settlement.manage`, audited): the worker's notice debt
  is calculated and shown (`exit.notice_owed_calculated`, warning NOTICE_OWED_NOT_DEDUCTED) but deducted only after
  HR confirms it; a settlement with both the notice pay and the compensation (warning NOTICE_AND_COMPENSATION_BOTH)
  is sent only after HR confirms that both are due. A recalculation that changes the confirmed amounts takes the
  confirmation back. The same call types the contract's compensation amount.
- `settlement_payments` (`POST …/{id}/payment`, `eos.settlement.manage`): HR records that the whole net of a
  CONFIRMED settlement was given or sent; the system sends nothing. One live payment per settlement (409 ALREADY_PAID;
  the same `idempotency_key` with the same content answers the first result, with other content 409 KEY_REUSED),
  never changed or removed; only for CONFIRMED and only for its net (database trigger too); the method, reference and
  reason rules of salary payments (bank transfer; cash only with the company's recorded exemption; no cheque);
  nobody records his own (400 OWN_SETTLEMENT); nothing to pay when the net is not above zero (409 NOTHING_TO_PAY).
  The reference, the reason and the note are never logged or audited. A CONFIRMED settlement cannot be cancelled,
  nor its exit case, so a paid one cannot either. A `paid_on` before the last working day is accepted with the
  warning PAID_BEFORE_LAST_DAY (dues may lawfully be paid early; Art. 88 only sets the latest day).
- A wrong payment record is reversed (`POST …/{id}/payment/reversal`, same right, not on one's own settlement, reason
  required; migration 0123): the payment row and the reversal both stay (`payment_reversals`), the settlement is unpaid
  again and stays CONFIRMED, and the right payment is recorded after it. The new payment names the reversal
  (`replaces_reversal_id`); a unique key over settlement and reversal lets in one payment per reversal, so the database
  itself holds "at most one live payment". No money, loan or custody item moves: those are settled by the confirmation.
- A confirmed notice deduction that a recalculation or a change of the case took back carries the warning
  NOTICE_CONFIRMATION_TAKEN_BACK until HR sets the exit lines again (deduct or not); while a debt is left, `submit` is
  refused (409 CONFIRMATION_OUTDATED). The stored warning is what remembers it.
- `PUT …/{id}/exit-lines` takes the amounts HR saw (`seen_notice_owed`, `seen_notice_pay`, `seen_compensation`, all
  optional): 409 AMOUNTS_CHANGED at the field when one is not current, and nothing is stored.
- A settlement without an exit case never gets a notice line; of type ART_77_UNLAWFUL it does get the compensation
  line, calculated from the type.
- One contract decides an exit: the one that covers the last working day (`exit_lines::contract_on`, the contract the
  wage of that day comes from), for the notice days of the case and for the notice money and the compensation of the
  settlement. A contract that starts later decides nothing; no contract on that day = read as indefinite, wage 0,
  warning NO_CONTRACT.
- The day a notice is given is not a day of notice: `notice_given_days = last_working_day − notice_date`, both sides.
- The last working day and the reason of a settlement that belongs to a case change on the case (which moves the
  settlement): other terms on `recalculate` are refused (409 TERMS_FROM_EXIT_CASE).
- `submit` recalculates first. When that takes back something HR confirmed (the amount changed since), nothing is sent
  and nothing is stored (409 CONFIRMATION_OUTDATED): HR recalculates, sees the new amounts and confirms again.
- Leave is paid on the exact days: `leave::payroll::annual_days` gives the balance in hundredths (shown, the quantity
  of the line) and in 1/36500 of a day (paid: `leave_wage × exact / (36500 × leave days per month)`, rounded once).
  `calculation.leave_days_exact` keeps the days paid; rows without it were paid on the hundredths. The liability report
  reads the same days.
- The legal rules behind these lines stay flagged for verification; the open questions are in the card.
