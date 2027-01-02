# T-0279 — Loan schedule changed month by month, from the run and from the employee file

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) · `phases/ROADMAP_CORE_HR.md`, Payroll and loans |
| Deliverable | Skip a month, undo it, change one month's amount and see the whole loan, where the payroll officer works |
| Role | claude-backend (claude-db for the migration) → claude-web |
| Owner | claude-backend (S1, S4 server, S5 server, S3 server); claude-web (S2, S4 web, S5 web, S3 web); S4b unclaimed |
| Status | ACTIVE — S1 merged 2026-12-29 (#951, migration 0124); the small loan fix (T-0116 qa29-1, qa29-2, l951-1) is merged (#972); S2 (web, in the run) built 2026-12-29, waits for review; S4 server built 2027-01-01 (migration 0130, #998), its web part built the same day, waits for review; S5 server built 2027-01-01 (migration 0132, #1004), its web part built the same day on the same branch, waits for review; S3 server started 2027-01-02 (migration 0142, `task/T-0279-s3-loans-in-file-server`), see "S3 server" below; S4b not started |
| Priority | P0 (S1, S2) · P1 (S3–S5) |
| Size | L (5 slices) |
| Depends on | T-0154 (loan lifecycle, done), T-0228 (consent, done); S2 needs T-0278 S2 |
| Reviewer | claude-qa; claude-db for a migration |
| Branch | S1: task/T-0279-s1-server · later slices: task/T-0279-s<N>-<slug> |
| Created / Started / Done | 2026-12-28 / 2026-12-29 (S1) / — |
| Source | (private: Datropix_HR-private/ai-workspace/knowledge/design/payroll-run-prototype-v3/ACCEPTANCE.md), loan lines and "Corrections after the approval" |

## What exists (code read on main d4fc5906e, nothing run)
- `loans::lifecycle::postpone` already moves chosen instalments to the months after the last one. That is close to the Owner's "skip".
  The word "postpone" (تأجيل) is never shown on a loan page or in its messages (Owner).
- `reschedule` makes a new plan for the free balance; `settle` records an early payment, by fewer or by smaller instalments;
  `timeline` gives the history; the loan has its request, files and consent.
- Not enough for S1 as it is: the trigger `loan_installments_check_status` (0036) lets an open instalment only move later and never change its
  amount; `loan_events.kind` has no value for the new actions; `postpone` refuses an instalment held by any run, also one that is only
  calculated, has a yearly limit, and needs a reason (review of PR #948).
- Missing: undo of a skip, a change of one month's amount, guarantors, the company's own loan type names.

## Decisions for S1 (claude-orch, 2026-12-28, on rows q948-1 to q948-5)
- **q948-1, how it is stored:** the changed part of the schedule is cancelled and written again as a new schedule version, as `settle_after_skip`
  does. The trigger is not loosened. One migration adds the new event kinds; claude-db confirms the shape before the build.
- **q948-2, a calculated run:** in one transaction the run lets the instalment go, the change is saved and the run is marked for a new
  calculation. A run that was sent, approved or locked refuses with 409 `IN_PAYROLL`.
- **q948-3, limit and reason:** a skip by the payroll officer does not count in the yearly limit and is not stopped by it; the limit stays for
  the employee's own requests. The reason is optional. A month after the end of service is still refused, with a clear message.
  Undo of a postponement that was counted gives the count back.
- **q948-4, undo with two skips:** no gap stays. The added months always follow the last month directly, so the later one moves earlier.
- **q948-5, guarantors:** S3 stores them and lets them be entered with the request. Until then S2 hides the field.

- **q948-8 (wrong pay if missed):** `settle_after_skip` finds the last schedule change among four fixed event kinds. The new kinds are added to it.
- **q948-9 (wrong pay if missed), undo has a limit in time:** refused when the skipped month is locked or its run was sent, or when the added
  instalment is deducted or held by a sent run.
- **q948-10:** `replace_free` gives new `seq` values and drops `postponed_from_month`. S1 stores the skipped months, so they show as 0 and can be
  undone.
- **q948-11:** payroll locks the run before the loan. "Let go and mark" starts in payroll or behind a trait, the run locked first; otherwise it can
  deadlock with a calculation.
- **An amount change of a skipped month** answers 409 `MONTH_SKIPPED`: the skip is undone first (our decision, 2026-12-29).
- An amount change of the last open instalment answers 409 `LAST_INSTALLMENT`: nothing after it can take the difference.
- Skip, undo and the one-month change all pass through `before_change` and `refuse_heavier` (consent, T-0228).

## Slices
- **S1 — server.** Skip one month (the existing move, shown as a skipped month of 0 plus one full month at the end); undo (the month returns
  and the added month goes); change one month's amount (only that month changes, the difference goes to the last instalment).
  Each is saved at once, with who and when in the timeline.
- **S2 — web, in the run.** Details of the loan and the edit drawer with its schedule, with T-0278 S3. Guarantors and description are locked
  here. No "postpone" button.
  After the company takes back a skipped payroll month, its loan installments stay in the added month at the end; the loan's drawer
  offers the undo button on that month, and the payroll page says so.
- **S3 — web and server, in the employee file.** The same drawer, with settlements, the employee's loans
  and his money movements. Guarantors are stored here (q948-5). After a loan is submitted, guarantors and
  description are never changed, only added to: the server and the database refuse a change.
- **S4 — the company's own loan types,** kept in settings. A type in use can be renamed or stopped, not deleted.
  The general loan policy is compared with ours (T-0154) first; the private list says which wording to confirm.

  Server (2027-01-01): `/v1/loan-types`. Each type follows one of today's two kinds for good; a rename changes no rule. The ways of payout are
  stored, with one default, and have **no effect yet**: every loan waits for its recorded payment, as before. The wage of the cap is the
  setting `loans.wage_basis` (full wage by default, or basic).

  Web (2027-01-01): the loans tab of the pay items has the table of types, the form and the wage of the cap; every request picks one of the
  types on offer, and every loan shows the name of its type. The form says that the way of payout is kept and not applied yet.
- **S4b — policy and types per legal entity** (not started, own slice). Today the policy is a row per key in `tenant_settings`, one for the
  whole company, and five places in the `loans` crate read it through `tenancy::settings::loan_policy`. Per entity needs: a policy table by legal entity with the
  company's values as the fallback, `loan_policy` by the employee's entity, `loan_types.legal_entity_id` (empty = the whole company), the
  entity in the settings page and its rights, and a decision on loans of an employee who moves to another entity. It changes no row of S4.
- **S5 — server and web: how a loan is paid out,** chosen per type: outside the system (today's way, recorded by hand) or as an addition in the monthly
  run. New money path: it needs its own design note, a claude-security look and the rule that one loan is never paid by both ways.

  Open from S4: the way must be fixed per loan when it is approved (a later change of the type must not move money of a running loan), and
  loans approved before S5 stay paid by hand, also those of a type that already says "in the run". The places it touches: the run's
  additions (outside insurance, end of service and the unpaid-day parts), calculate again, send back, delete and skip a run, a person taken
  out of a run or held, corrections, the final settlement, the bank file, and `disburse`, which must refuse a loan the run pays.

  From the review of #998 (q998-4): every new type starts with "in the run" as its default, stored while it had no effect. S5 must not switch
  these on silently: the company is asked, type by type or once, before the run pays anything. The note of the form goes with S5.
  **Decided by claude-orch, 2027-01-01:** such a type works for new loans from this release on, without asking the company: no customer has stored types yet. No loan of
  before is switched.

The Owner approved the loan design on 2026-12-29. The private list holds it (rows K1–K8). The schedule shows the whole history of the loan, closed
loans included (read only).

## Rules by the Owner (2026-12-28, rows K6–K8)
- Once a run is sent, a loan is not skipped, changed or rescheduled from it: the buttons are gone and the server refuses.
  q950-1: an instalment held by a sent, approved or locked run answers 409 `IN_PAYROLL` from every route; later free months can still be
  changed in the employee file.
- A settlement is made only in the employee file, never from the run.
- A settlement can carry notes and an image or a file.

- Any coming months can be skipped ahead, next to each other or not, many times in one loan, without a limit for the officer (K9).
- Every loan action shows who did it and when: skip, undo, amount change, settlement, additions to guarantors and description (K10).
- When the company skips a whole payroll month, the same rule holds: that instalment goes to one added month at the end and the other
  months keep their month and amount (Owner, 2026-12-29, K11). This replaces the shift of all later instalments.
  q952-2: an instalment skipped this way and then recorded as paid outside is settled at its new place, the added month goes, and the other
  months stay. q952-4: an added month after the end of service is taken by the final settlement, as today.
- q952-5: a change rewrites only its own part of the schedule, so a long loan does not reach the limit of 2000 rows (`MAX_SEQ`).

## Rules that stay
- The instalments always add up to the principal. A deducted instalment, or one held by a sent run, never moves.
- Nobody changes his own loan. The consent rule (T-0228) holds: 409 `CONSENT_REQUIRED` when a month would take more than agreed.
- A change to a month inside a calculated run marks that run for a new calculation, or is refused; never a silent difference.

## Files / areas locked
- `backend/crates/loans/**`, `backend/bins/api/src/routes/loans.rs`, `contracts/openapi.yaml`, generated client, migrations: S1, S3 and S4
  probably one each (number given by claude-orch when the slice is close to merging), `web/src/modules/loans/**`, `web/src/mocks/loans*.ts`,
  `packages/i18n/locales/{ar,en}/loans.json`
- S4 web also `web/src/modules/payroll/paySettings/items/**`, the choice of one setting in `web/src/modules/settings/**`, the name of the type in
  `web/src/modules/{approvals,reports}/**`, and the texts `payroll.json`, `admin.json`
- S1 also `backend/crates/payroll/src/**` (letting the instalment go), agreed with T-0278 S0; S2 the run's amount drawer in
  `web/src/modules/payroll/**`, after T-0278 S3 has made it; S3 the pay tab of the employee file in `web/src/modules/**`

## Acceptance criteria
- [ ] Skip two months that are not next to each other: both read 0, two full months stand at the end, every other month is unchanged.
- [ ] Undo of one of them removes one added month, leaves the other skip as it is, and no month is missing before the added one.
- [ ] Skip this month while the run is calculated and not sent: saved, the run asks for a new calculation, and after it the deduction is 0.
- [ ] Undo is refused for a closed month and for an added instalment already taken; no month ever takes two instalments because of an undo.
- [ ] The payroll month is skipped, the loan changes afterwards (another skip, an undo, the added month skipped again), and the skipped
      instalment is then recorded as paid outside: that instalment is found through its skip and settled once, and no other instalment moves.
      If its amount changed, it is refused and the next step is an early payment on the loan. Other refusals only when recording is really
      impossible, each with its true reason (q948-8; decided by claude-orch 2026-12-29 after the review of #951). A loan shifted before 0124
      keeps the old rule: only while that shift is its last change.
- [ ] An instalment held by a sent, approved or locked run: skip, undo and amount change are refused with 409 `IN_PAYROLL`; a later free month
      of the same loan is saved (K6, S1). The sent run's page shows no loan action (S2) and no settlement action in any stage (K7, S2).
- [ ] A settlement keeps its notes and its file, and the file opens from its name (K8, S3).
- [ ] Twelve skips in one loan, and undo of one in the middle; two months that are not next to each other skipped before their runs exist (K9).
- [ ] The company skips January while March is already skipped: March stays 0, one month is added at the end, no other month changes (K11).
- [ ] The company skips a month, the instalment is recorded as paid outside, and no later run deducts it (q952-2).
- [ ] A loan of 60 months takes 60 changes (q952-5).
- [ ] The answer for a loan names the person and the time of each skip, undo and amount change (K10, S1); settlements and additions too (S3).
- [ ] A third skip by the officer in one year works; the employee's own request above the limit is still refused.
- [ ] One month changed by an amount: the last instalment takes exactly that difference. Decided and tested: a new amount above the
      remaining balance, and a last instalment that would fall to zero or below.
- [ ] A deducted month and a month in a sent run are refused; two people saving at once: the second gets 409 `STALE`.
- [ ] The run's table, the payslip and the loan show the same instalment after a new calculation.
- [ ] An UPDATE of guarantors or description after submission is refused by the database too (S3).
- [ ] Isolation test for every new table; permission matrix row for every new route; every write audited.

- [ ] S4: every loan from before has its type and not one other value of it changed; a renamed type keeps its rule; a used type is not
      deleted, a stopped one takes no new request and its loans go on; the default way is always an allowed one.

## Open points
- S4: the approver's request card shows the name of the type to who may read loans (read from the loan). Anybody else sees the kind: the facts of
  the request hold only that, a server part. The total by kind in the loans report stays by kind (server); its rows show the type.
- S4, rows of the review of #998 for claude-backend, none blocks:
  - q998-1 (done in S5) `payroll/src/payslips.rs:155`: the source of a payslip line takes the loan's name from the kind. After a rename the loan, the
    statement and the report say the new name, the payslip source the old word; amount and line are right. Read the type by `record_id`,
    or document it as the name of the kind.
  - q998-3 (done in S5) `loans/src/types.rs:184, 615`: no test runs a request against a stop or a delete at the same moment. Without `FOR KEY SHARE` the
    present tests would still pass, and a request could slip in after a stop. Add a test with two transactions.
  - q998-5 `loans/src/loans.rs:831`, extends s559-1: HR who may ask on behalf, without a payroll right, can find the full wage from ABOVE_MAX;
    with BASIC_WAGE the basic wage too. Same fix as s559-1.
  - q998-7 (done in S5) `eos/tests/loan_types/mod.rs:541`: the migration test has loans ACTIVE, REJECTED and PENDING; add COMPLETED, CANCELLED and one
    that is paid out.
  - w-4 (web, from the review of #1004) after the bank file of the run was exported, a loan on it can neither change its way nor be cancelled, also when the run is
    open again. The page offers both and says it after the refusal. Hide them when the run tells that it was exported (`wps_exported_at`).
  - w-10 (web, from the review of #1004) the warnings of an exit case, LOAN_PAYOUT_IN_PAYROLL among them, are shown on no page.
  - q1002-6 (review of the web part): the totals of the loans report are by kind and carry the word of the kind, also when the company renamed its
    type, while the rows show the type's name. Give the totals by type, or the name of the ready type with each kind.
- What a settlement does to the schedule is our rule today (from the last instalment, or smaller ones). Compare it when it can be seen.

Left open by the review of #1004 (S5), nothing built:
- q1004-9: a run opened again after its bank file was exported keeps every loan it carries, also one added after the reopening, which the bank never saw.
- q1004-10: HR cannot say "the bank did not pay it" for such a loan. Until then the only way out is to pay it with that run. If the person is no longer in that run,
  the loan stays on it and his settlement cannot be sent.
- Somebody who comes back under the same record after a confirmed settlement: no run pays him a loan, only by hand.
- q1004-1 (first of these): a salary and its loan for January; February is already sent or locked with an instalment taken, then the bank returns January. Undo of the payment says LOAN_REPAID, so all of January stays "paid" and the loan goes on being collected. Needs a recorded way out: give the instalment back by a correction, or take back the salary part alone.
- q1004-4: `wps.rs` puts the loan into "other earnings" of the wage file, so it is declared as wage, and it raises the earnings in the "over half" check. Decide with the wage file rules.
- q1004-5: recording a salary pays the loan without `loans.loan.disburse`; the approval facts of the run do not show the count and sum of loans. Add them.
- q1004-6: 0132 accepts "paid" with any LOCKED run; it does not check that the run has his payslip or a recorded payment (second layer only, the code does it right).
- q1004-7: not tested: a carried salary, net below zero, no contract, a last day set after the lock, a late payment.
- q1004-12: `fill_leaver_ways` (`loans/src/run_payout.rs`) asks for the right anywhere, not on that employee: who may pay loans in one branch and only read in another can tell from the extra way that somebody leaves. Ask for the right on the employee, as `set_way` does.
- q1004-13 (with q1004-10): the person drops out of a run that was reopened after its bank file, and the bank did pay: nothing can record it. Needs a recorded "the bank paid it / did not pay it".

## S3 server: what it is, what is done, what is next
Branch `task/T-0279-s3-loans-in-file-server`, on main and #1017. Migration number 0142.

Decided:
- Guarantors are names in one text, separated by commas, not linked to employees. They and the description are written with the request and never
  change. What comes later is a row of its own (`addToLoan`), with who and when, and never changes either.
- A settlement has its own files (`/v1/files`, owner type `loan_settlement`), its notes, and who recorded it (`listLoanSettlements`). HR adds the file
  also after the settlement closed the loan. Opened by who opens the loan's papers.
- The history names the person of every step on the loan itself. The employee's own view names nobody, as before.
- A new plan and a settlement keep what a month took before and after, so an agreed amount never changes without a trace.
- The list: what a month takes, first and last deduction month, on `Loan`. Totals of one employee: `getLoanSummary` with `employee_id`.

State:
- [x] `contracts/openapi.yaml` and the generated client (web can start).
- [x] Migration 0142, code, tests (`eos/tests/loan_file/mod.rs`), registry and seed of the new table, permission matrix.
- [x] Build and suites, see below.
- [x] The request takes the monthly amount instead of the number of months; a loan paid by hand has its due date (`changeLoanPayoutWay`).
- [ ] The employee's money movements: the rows of his loans are complete in `listLoans` (`created_at`, `payout_due_on`,
      `disbursement.paid_on`, type, `principal`, `payout_way`, `stage`). Not built, a slice of its own: movements that are no loan, and the export.

- [x] The request itself takes the way of payout, its due date (by hand), from who may change them later, and files; the preview says who may.

**Built and tested 2027-01-02 (Mac, main 5846ffe29 merged, 0142 unchanged).** Loans unit 48, eos unit 61; `loans_lifecycle_db` 106 (104 in the first run; two
tests of the guarantors read and wrote as the table owner without a company, corrected, then all 8 of `loan_file` green), `eos_loans_db` 3; db with isolation,
catalog and migrations 104; unit tests of approvals 61, people 130, payroll 287, reports 48; api: files 4, consent 4, catalog 3, permission matrix 10,
routes 5; clippy of the workspace; contract check. The first build found no fault in the code of the slice, only in three tests.

**Sent twice, stored once, server (claude-backend, 2027-01-02, branch `task/T-0279-s3-repeat-guard`, on #1030).** Migration 0144. Compiles (`cargo check --workspace --all-targets`, no warnings, 2027-01-02, both branches joined). No Rust test has run yet: they come from CI.
- A loan request and an early payment take an optional `idempotency_key` (one UUID per opened form), the pattern of punches and payments. Unique per
  company and action. Same key, content and sender: the stored one as it is now. Otherwise 409 `idempotency_key` KEY_REUSED. Rights are checked first.
- `schedule_version` is not content, so a form that was closed, opened again and read the new plan still gives the same payment.
- An early payment without a body (the old call, no payment record) takes no key.
- Review (approved 2027-01-02): q1040-1 the answer carries `repeated: true` when it is the stored loan or payment, and leaves the field out
  otherwise; q1040-2 a repeated request shows the additions and names as every other answer does, with a test; q1040-4 at q1030-2 above.
- [x] Sign-off of 0144 (sha256 `350ce0aa…`, unchanged since). [ ] Build, `loan_repeat` (3 tests), the loan suites, db, contract check.
  [x] Web sends the keys and reads `repeated` (branch `task/T-0279-s3-repeat-key-web`).
- **Deploy order: API before web** (q1040-3). A server without this change answers 400 to the key, so the web part lands together with #1040 or after it.

**Forgiving a loan, server (row s3m-2 of T-0280; claude-backend, 2027-01-02, branch `task/T-0279-s4-forgive-loan-server`, on #1040).** Migration 0145. Compiles (`cargo check --workspace --all-targets`, no warnings, 2027-01-02, both branches joined). No Rust test has run yet: they come from CI.
Scope by claude-orch: parity first, so only the whole rest, by hand. Details of the reference are in the private notes only.
"Ours" = the sources say nothing and this is the careful choice; "rule" = claude-orch's rule for this slice. claude-jisr is asked how it is done there; if the answer differs, the reference wins.

| Option | Effect | Source | There or new |
|---|---|---|---|
| End-of-service settlement | A forgiven amount is never in it | rule | new, tested |
| The whole rest is forgiven by hand | Every open installment is FORGIVEN. Any day, only while the loan is paid out and not closed | ours | new |
| Who may | Own right `loans.loan.forgive`, per employee in reach; no ready role has it, only the company owner, who gives it on | ours | new |
| One's own loan | Refused (OWN_LOAN) | rule | new |
| Approval | None: own right, required reason, and the employee is told | ours | open (s4-2) |
| Reason | Required, 10 to 300 characters | rule | new |
| A run that is only calculated | Lets the installment go and asks for a new calculation, as for a skipped month | ours | new |
| A sent, approved or locked run, or one whose bank file went out | Never changed: what it holds is still deducted (`left_in_payroll`), then the loan closes. A run that comes back gives the month back open: `open_after_forgiving` shows it, and it can be forgiven too | rule | new |
| Payslip and run | No line: nothing is deducted | ours | nothing to build |
| The loan | `forgiven` beside `repaid` and `outstanding`; closed with any forgiven part: `completed_via` and `stage` FORGIVEN, never REPAID | rule | new |
| History | FORGIVEN with who, when, why, how much and which months | rule | new |
| What the employee sees | Amount, day and reason in his loan, without the name; the notice LOAN_FORGIVEN (no amount in it) in place of "fully repaid" | ours | new |
| Statement | Own total "Forgiven (not repaid)"; never the repayment certificate | rule | new |
| Lists and reports | Own total and own column, never in "repaid" | rule | new |
| Sent twice | `idempotency_key` and `repeated`, as for requests and early payments | ours | new |

- [x] Contract, migration, code, tests (`crates/eos/tests/loan_forgive` 9, unit tests, permission matrix), README.
- [ ] Build and run them. [ ] claude-db sign-off of 0145. [x] Web: the action, the words for FORGIVEN and the new right, the subtitle of the loans card (in review, log of 2027-01-02).
- Review (approved 2027-01-02): q1043-2 `Loan.open_after_forgiving` = what is still owed after a forgiving (a run held it, or gave it back), null when
  nothing was forgiven; the PART notice goes out once per forgiving. q1043-4 five more tests: a returned run, an exported bank file, a settlement
  already sent, a skip or an early payment at the same moment, the right for another legal entity. q1043-3 (the web's words for the notice in both forms, the stage, the history and the right; the reason is read by the employee and cannot be undone) is built with the web part.
- **Deploy** (q1043-1): nobody is given or uses `loans.loan.forgive`, the company owner included, until every api and every worker runs this
  release. An older one cannot read a loan with a forgiven installment, and an older worker that closes such a loan writes PAYROLL: the paper then is a
  repayment certificate. After the first forgiving the release is not rolled back.
- Ideas for after parity, not built: s4-1 forgiving without a person; s4-2 an approval chain for it; s4-3 taking it back;
  s4-4 chosen installments or an amount (0145 can hold both as it is).

Different from the reference on purpose (claude-orch 2027-01-02, for the Owner in one line each):
- **No payment date in the request.** There the form of a new loan takes the day it was paid, when it is paid outside the run. Here the payment is
  recorded after the approval, with the payout: no money goes out before somebody approved it.
- **A due date only for a payout by hand.** There the form asks for it with both ways. Here a loan paid with the run is always paid by the
  employee's next run, so a date would say nothing, or change which run pays it.

Review of #1030 (approved on reading at f0fd834bc):
- [x] q1030-1: the approval of a loan carries `monthly_amount`, the largest installment: facts, catalog, money facts, the printed paper, the
      operator's check, with tests. Left for claude-web: the screen's words for this fact (`approvals.json`) say "New monthly installment", which is
      right for a change and wrong for a request.
- [ ] q1030-2, before the first real customer's data, not built: a guarantor's name can neither be corrected nor erased, because request and
      additions never change. Needed: a controlled, audited redaction (the text goes, that it was redacted, by whom and when stays) and a
      retention period. Also in `knowledge/pdpl-checklist.md` §6. The redaction covers `loans.request_hash` too (q1040-4): it is made of the
      sent texts and would confirm a guessed name; it goes together with the text (`idempotency_key` then goes as well: both or none).
- [x] q1030-4: another due date of a payout by hand stands in the history with the old date, the new date and who (`PAYOUT_DUE_CHANGED`, in 0142).
- [x] q1030-5: tests for HR of another legal entity, a reader with only `loans.loan.read`, a monthly amount that needs too many months, and the
      due date that goes when the payout moves into the run.
- [x] q1030-6: the files of a request have an owner type of their own (`loan_request_file`) and never count as the signed consent; only a clean
      `loan_paper` does, as before. No SQL change.
- [x] q1030-7: `loans.loan.request` or `loans.loan.request_on_behalf` is enough to send a file before the request.
- [x] q1030-8 (web, done on #1029): the label is "Due date of the payment", with "not paid yet" beside it until a payment is recorded.

## Evidence (filled by owner before moving to review/)
S1 (server), PR #951, claude-backend. The boxes above stay open for the reviewer. Tests by name in `backend/crates/eos/tests/loan_months/mod.rs`
unless another file is named; numbers of each suite are in the PR text and in `reports/daily/2026-12-29_claude-backend_T-0279-s1-step2.md`.
- Two skips, undo of one, skipped ahead of the runs: `months_are_skipped_ahead_and_taken_back_without_a_gap`; twelve skips and 60 changes:
  `twelve_skips_in_one_loan_and_sixty_changes_of_a_long_one`.
- Calculated run: `a_calculated_run_lets_the_installment_go_and_asks_for_a_new_calculation`, `a_calculation_and_a_skip_at_the_same_moment`.
- Sent run: `what_a_sent_run_holds_is_refused_and_later_months_are_free`, `an_undo_that_would_move_what_a_sent_run_holds_is_refused`.
- Company skip (K11): `a_payroll_month_the_company_skips_moves_one_installment`, `a_month_that_is_zero_already_moves_nothing_when_the_company_skips_it`;
  paid outside (q952-2) `an_installment_paid_outside_is_never_deducted_again`; q948-8 (new rule) the tests of
  `backend/crates/eos/tests/loan_months/paid_outside.rs` and the generated sequences in `sequences.rs`;
  q952-4 `a_month_added_after_the_end_of_service_is_in_the_final_settlement`.
- Amounts: `one_amount_changes_and_the_last_installment_takes_the_difference`. Rights, own loan, STALE, consent, who and when (K10), closed loan, audit:
  `the_rules_of_every_action`. Yearly count: `an_undone_postponement_gives_its_count_back`.
- Isolation: registry row and six foreign key probes in `tests/isolation`. Permission matrix: three rows.

S2 (web, in the run), claude-web, branch `task/T-0279-s2-loans-in-run`. Code in `web/src/modules/payroll/run/loans/`; tests `loanPlan.test.ts` (the cases of
`month_plan.rs`, same names) and `loanDrawer.test.tsx`. Mocks only, not run on a real server. The boxes above stay open for the reviewer.
- Skips apart from each other and one amount, seen before saving and saved together; the sum is shown and equals the loan: `several skips and an amount are seen before they are saved, then saved together`.
- Sent run, read-only right, own loan: no buttons (three tests under `who may change it, and when`). No settlement in the run.
- One call per change on the server: a refusal in the middle, a lost answer, a loan changed by somebody else and a run sent meanwhile each say what was saved
  (`what is not saved is never claimed`).
- Review of #971, fixed with tests: B1 (the money of an early payment is no closed month; the case of `closed_months.rs` stands in `loanPlan.test.ts`), q971-1
  (after a lost answer "not known", never "not saved"), q971-2 (the look-up leaves the 0.00 rows out), q971-3 (such an undo is refused before saving), q971-4 (a
  change names its installment, not its month), q971-5 (no change offered in an earlier month whose own payroll is closed).
- Not built, no server field or route: guarantors (S3). Another monthly amount or start month from this drawer: not built, `reschedule` stays on the loan's page.
  See `reports/issues/2026-12-29_loan-changes-in-one-call.md`.

S4 (server), claude-backend, branch `task/T-0279-s4-loan-types-server`. Tests in `backend/crates/eos/tests/loan_types/mod.rs`:
- Ready types, own types, ways and default, names, versions, audit: `every_company_has_the_ready_types_and_adds_its_own`.
- Rule through a rename, payslip line, filters, the advance switch: `a_type_keeps_its_rule_and_its_loans_through_a_rename`.
- Used and stopped: `a_used_type_is_switched_off_and_not_deleted`. Rights and another company: `who_reads_and_who_changes`.
- Wage basis: `the_cap_counts_the_full_wage_until_the_company_says_the_basic_one`.
- Migration on loans of the release before, and that release writing on: `the_migration_gives_every_loan_its_type_and_changes_nothing_else`.
- Run on the Mac: all 79 tests of `loans_lifecycle_db` (six new), `tests/isolation`, lint of the changed crates, format, contract check, web type
  check. CI at 766b9f50f: all Rust tests pass but two, among them the permission matrix.
- Red in CI on 2027-01-01 and not from this branch (main 48e1eba6f fails the same lines): two tests of `reports_db.rs` (a violation dated two days
  ago is in the last year, the report starts on 1 January) and one of `payments.test.tsx` (the first of the month is the day of the lock).
  With the violation dated today all 14 report tests pass here. Both tests need a date that does not depend on the day; not changed in this PR.
- Isolation: one table row and two foreign key probes. Permission matrix: two rows, the other two routes in `who_reads_and_who_changes`.

S4 (web), claude-web, branch `task/T-0279-s4-loan-types-web`. Mocks only, not run on the real server. Tests `paySettings/items/loanTypes.test.tsx`
(page) and `modules/loans/loanTypeChoice.test.tsx` (request and names). Pictures in both languages, desktop and phone width, outside the repo.

Section 2 of the private build sheet, row by row:

| Row | State |
|---|---|
| The card, its extra limits and history | Done before, kept |
| Picker of the legal entity | Missing: S4b, needs the server |
| Largest loan in monthly wages | Partly: the list ends at the limit of the server (24); the end wanted by the private sheet needs the server. "No limit" stays |
| Wage the cap is worked out from | Done, saved with the same step as the cap |
| More than one open loan | Done before, kept |
| Saving the policy | Our save step, kept as decided |
| Table of types, its columns and row controls, question before a delete | Done. Delete only for an own type without a loan (rule of the server); the others are switched off |
| Add a loan | Done |
| Form: two names, description | Done; names are never locked, also those of the ready types |
| Form: payment card, two ways with their explanations | Done as a stored choice; it has no effect before S5, and the form says so |
| Form: default way locked, "set as default" on the other, which ticks it | Done |
| A new type starts on, in the run ticked and default | Done |

- A new own type follows the rule of a loan. The server could also take the rule of a salary advance; the form of the sheet has no such choice.
- The switch of the salary advance shows what can be asked for: on also turns `loans.advance_enabled` on when the policy held it back.
- No loan page has a filter by kind, so there is none by type.
- Messages at their field: NAME_TAKEN (the name it is about), TYPE_STOPPED, OTHER_KIND and a type that is gone (at the type, which must be picked
  again); in the dialog: TYPE_USED, READY_TYPE, STALE_VERSION (the other person's values are shown, what was typed stays).
- q998-2: the settings page offers the two wages by name, and the text of the cap speaks of the chosen wage. q998-4: no text says that the run pays
  a loan. q998-6: a limit of 0 in the answer is said as "the wage it counts is zero"; when the server sends no limit, only "above the limit".
- Run on the Mac on 2027-01-01: all web tests (4497 pass; one fails, the date-dependent one of `payments.test.tsx` named above), the texts package,
  type check, lint, build with the bundle budget. Keyboard: the switch of a type and the "set as default" button. Not tested: the real server.

S5 (server), claude-backend, branch `task/T-0279-s5-loan-payout`, on #998. Tests in `backend/crates/eos/tests/loan_payout/mod.rs`:
- The way: default of the type, changed until paid, refusals, rights, own loan, audit: `the_way_comes_from_the_type_and_changes_until_the_loan_is_paid`.
- Once, from the calculation to the last installment; every other line, limit, base and payslip equal before and after; reopened; the payment taken back and
  recorded again: `a_loan_is_paid_once_with_its_run_and_repaid_from_the_next_month`.
- Trial run, two open runs, deleted, returned by the approver, another pay group, skipped month: `an_open_run_that_no_longer_pays_it_gives_the_loan_back`.
- Leaver, consent: `a_loan_waits_while_it_cannot_be_paid_and_a_leaver_is_settled_without_it`, `a_settlement_is_not_confirmed_while_a_run_pays_him_a_loan`.
- Two at the same moment: `two_at_the_same_moment_never_pay_it_twice_or_lose_it`. The database: `the_database_keeps_a_loan_on_its_run`.
- Review rows of #998: q998-1 done (the payslip's source reads the type by the loan), q998-3 done (`a_type_taken_by_a_request_at_the_same_moment_is_not_deleted`),
  q998-4 done (loans of before keep "by hand" by the default of 0132; texts changed), q998-7 done (settled, cancelled and paid-out loans in the migration test).
- Isolation: one foreign key probe. Permission matrix: one row.
- Run on the Mac with #998 and main of that hour in: the seven new tests; payroll unit tests, `pay_groups_db`, `pay_items_db`, `pay_items_migration_db`, `payments_db`,
  `payroll_db`, `payslip_files_db`; contract check. Before that merge: the other tests of `loans_lifecycle_db`, the payroll suites from `attendance_reminder_db` to
  `pay_group_settings_db`, lint of the changed crates. The rest (`reopen_db` and later suites, permission matrix, isolation) only in CI (#1004): the disk was full.
- Red in CI until the web has the texts of LOAN_PAYOUT and LOAN_PAYOUT_WAITS: two tests of `payrollModel.test.ts`; see `reports/issues/2027-01-01_loan-payout-web-texts.md`.
- Review of #1004, server fixes (branch `task/T-0279-s5-leaver-fix`): **B1** no run pays a loan to who is known to leave (a confirmed exit case, a settlement that was sent or confirmed): payroll
  asks through the port `payroll::Leavers` (`eos::leavers`), and the confirmation or the sending takes his unpaid loans off the open runs and sets them to "by hand". A sent or locked run keeps
  its loan; the case and the settlement say LOAN_PAYOUT_IN_PAYROLL. **q1004-3** a run reopened after its bank file was exported keeps its loan (409 BANK_FILE_EXPORTED). **q1004-2** the month check
  says LOAN_NOT_PAID_OUT for a loan on an earlier, locked run. Tests: `no_run_pays_a_loan_to_who_is_known_to_leave`, `no_run_pays_a_loan_once_the_settlement_is_sent`,
  `a_sent_run_keeps_the_loan_of_a_leaver_and_hr_is_told`, `what_an_exported_bank_file_carries_is_not_paid_by_hand`, `an_exit_and_a_calculation_at_the_same_moment_leave_no_loan_on_the_run`.
  Run on the Mac, all green: the whole loans and eos suites (91 loan tests, 11 of them on the payout), payroll unit tests, `month_db`, `month_order_db`, `payments_db`, `reopen_db`, permission
  matrix, `loan_consent_api`, `me_api`, `payroll_details_api`, the static scan, lint of the five changed crates, contract check. Not run: the other payroll and isolation suites.
  CI stays red until #999 (0131) is in main: the test of gapless migration numbers.
- Second round, same branch. **B1b**: an exit case that is still a draft counts when the exit is decided: an approved resignation opened it or found it open, or a recorded END / NOT_RENEW of
  a contract review opened it (final there; the api always opens the case with it). A draft HR opened itself does not. **q1004-11**: for who is known to leave "by hand" is always
  allowed, and `payout_ways` says OUTSIDE to who may change the way (never to the employee himself). **q1004-8**: such a run keeps its loan also when the person is no longer in it
  or has no contract. Tests: `no_run_pays_a_loan_after_an_approved_resignation`, `a_draft_case_counts_once_the_exit_is_decided`, and more steps in
  `what_an_exported_bank_file_carries_is_not_paid_by_hand`.
  Run on the Mac, green: the whole loans and eos suites, `month_db`, `reopen_db`, `payments_db`, lint of people, loans, payroll, eos, api and worker, the static scan, contract
  check. Not run again after this round: the permission matrix and the people suites.

## Log
- 2026-12-28 claude-orch: card created. Nothing built.
- 2026-12-29 claude-orch: loan design approved by the Owner; K6–K8 added; the q948-8 criterion had its steps in the wrong order, corrected.
- 2026-12-29 claude-backend: S1 claimed (server only). Step 1: migration 0124 (local number) and the design note, in the draft PR; the build waits for the check of the migration.
- 2026-12-29 claude-backend: S1 built (step 2): server, contract and client, texts of the payroll skip pages. PR #951 stays a draft until migration 0124 is checked again.
- 2026-12-29 claude-backend: review of #951, B1 fixed: paid outside is recorded after any later change of the loan; q948-8 changed to the new rule.
- 2026-12-29 claude-backend: a payroll month opened and skipped again lists the installment its earlier skip moved, so it can still be recorded as paid outside.
- 2026-12-29 claude-backend: a run whose skip moved installments that still wait is not deleted (409 SKIP_MOVED_LOANS); generated sequences test this and every other mix of skip, open, delete and record.
- 2026-12-29 claude-backend: small loan fix built (T-0116 qa29-1, qa29-2, l951-1), no migration: tests `loan_months/closed_months.rs`, the generated sequences also send runs back and compare `skipped_months` and `can_undo` after every step.
- 2026-12-29 claude-web: S2 built: the loans of a person inside the run, and the schedule changed there with a preview; ready for review.
- 2026-12-29 claude-web: S2 on main with #972: texts for its refusals (MONTH_CLOSED for a part payment and a postponement, PAYROLL_BUSY, LOCKED_MONTH), each tested; can_undo is taken from the server.
- 2026-12-29 claude-web: S2 follow-up (branch `task/T-0279-s2b-loan-list`): q971-6, q971-8 fixed; q971-7 for skips made on the page, a skip the server hides needs a field (issue, point 7).
- 2026-12-30 claude-web: S2 follow-up (branch `task/T-0279-s2c-loan-messages`): q974-13 (loans, and amounts changed or deleted), q975-1, q975-2; the riyal symbol in the sentences and headings of payroll; paying somebody again from the left-out list now says so.
- 2026-12-30 claude-web: review of #977 fixed: q977-1 to q977-7, and the text of PAYROLL_BUSY for a loan speaks of the one change.
- 2026-12-30 claude-web: S2d (branch `task/T-0279-s2d-real-run-fixes`): rows F1, F3, F4, F6 to F12 of the run with the real server, and q976-13 to -15. F2 is its own slice. Server parts in `reports/issues/2026-12-30_run-words-and-names-from-the-server.md`.
- 2026-12-30 claude-web: review of #979: the word is «الخصومات» as in the approved design, the loan drawer «خصومات القروض»; q979-1, -2 (text), -3, -4, -6 fixed. Open: q979-5, and the server part of q979-2 (it never answers CONSENT_REFUSED to a change of a running loan).
- 2027-01-01 claude-backend: S4 claimed and built (server): own types of loan, payout ways stored without effect, wage basis of the cap. S5 stays its own PR; per legal entity is S4b.
- 2027-01-01 claude-web: S4 web built on #998: types of loan on the pay items page, the wage of the cap, the type in requests and on every loan; q998-2, -4, -6. Rows q998-1, -3, -5, -7 written down for claude-backend.
- 2027-01-01 claude-web: review of #1002 fixed: q1002-1 to -5 (an advance held back by the policy, both halves of turning it on, the note above the ways of payout, the help of the chosen wage), pictures taken again. q1002-6 is a server part.
- 2027-01-01 claude-backend: S5 built (server): a loan paid out with the payroll run, its way per loan, paid and taken back with the payment of the payslip.
- 2027-01-01 claude-backend: review of #1004, B1, q1004-2 and q1004-3 fixed with tests; the question of q998-4 is decided.
- 2027-01-01 claude-backend: B1b, q1004-8 and q1004-11 fixed with tests.
- 2027-01-01 claude-web: S5 web built on the same branch: the way of payout on the loan (change, run and month, the reason when it cannot change), its column, amount and place among his loans in the run, the words of every refusal (also BANK_FILE_EXPORTED of the leaver fix), the settlement, the deletion of a run, the salary payment, and the note of the type form. Tests: `loans/payoutWay.test.tsx`, `payroll/run/loans/loanPayout.test.tsx`, one case each in `payments.test.tsx` and `eos.test.tsx`.
- 2027-01-01 claude-web: web review of #1004 answered: B1 (the month the deduction starts) and w-1, -2, -3, -5 to -9; w-4 and w-10 are rows above. `reports/reviews/PR-1004_T-0279-s5-web_review.md`.
- 2027-01-02 claude-backend: S3 server started: contract and client first, for the web part.
- 2027-01-02 claude-web: S3 web claimed, branch `task/T-0279-s3-loans-in-file-web` on #1026. State of the steps, kept up to date here:
  - q1026-10 (T-0280): done, exemptions are ended oldest first, and "only some ended" is said; two tests.
  - W1 to W3: built on both contract steps of the server branch. List and payouts (with the due date) in the pay tab, the drawer without a run, settlements with notes and a file that opens by its name, guarantors in the request and added later, months or monthly amount in the request, every action by its right. Tests `loans/file/fileLoans.test.tsx`, 180 in the loans module.
  - W4: done. 44 pictures ar/en, 1440/390 (not in the repo). What they showed was fixed: the cell under a pinned column, "close" in place of "back" in the file, actions above the original request.
  - Checked: full web suite 271 files, 4886 tests passed; tsc, lint, build, bundle budget. On mock data only, no real server.
  - Web part of the acceptance rows marked S3: settlement notes and file with opening by name; who and when for skips, undos, changes, settlements and additions. The same rows on the server: #1030.
  - Guarantors are shown only in the details of a loan, where the answer sends them. Both fields say that the employee can read what is written there.
  - Open: changes of the schedule are saved together, as in the run's drawer. Not built, no server route: movements that are no loan, an export from the server. An early month without a run whose payroll is closed is still offered, the server refuses it in words. Corrected 2027-01-02: this line said that there is no picture of the reference's page and that its form for a new loan was never looked at. Both were wrong. The list is now compared with its pictures (the order of the columns follows them), and the form with its captured code: payout way, due date and files are in our form too. A picture of that form while open does not exist.
  - Next: independent review of #1029, after #1026 and #1030.
- 2027-01-02 claude-web: review of #1029 fixed on the same branch, head in the PR:
  - [x] q1029-1 (blocker): after a lost answer the payments are read and compared with those of before; found = recorded, its file goes to it; not found = said, and a retry is safe by the version of the schedule; not readable = the button only looks. The request the dialog opened with stays. Six tests, each ending with one payment. The same hole was in postponing, in another plan and in the new request, fixed there too. Payout, its correction, cancelling, additions and the change request are refused by the server the second time; skip, undo and the amount of a month looked it up already.
  - [x] q1029-2: a payment is offered only after the requests are read; a failure says why, with a retry.
  - [x] q1029-3, q1029-4, q1029-5: a failed file is a warning that says where to add it; after a lost upload the files are read; the upload starts after the payment is recorded and has a time limit.
  - [x] q1029-6: the note and the guarantors say that the employee can read them.
  - [x] The form of a new loan asks for the payout way, its due date (by hand) and files, only from who may say it. Files of the request stand apart from the signed papers.
  - [ ] For a server builder, later, needs SQL: the server itself should refuse a repeated payment and a repeated request (idempotency key). Until then only the page prevents it, and a request that arrives after the page looked can still be a second one.
  - Checked at bb14c30ce: full web suite 271 files, 4898 tests passed; tsc and lint clean. Mock data only. Not run: build and bundle budget on this head, a real server.
  - Handoff: #1029 is ready for the second look at q1029-1. Next: look through the new pictures of the form (taken ar/en, 1440/390, no page wider than the screen, not looked at yet), build, then the real server.
- 2027-01-02 claude-web: second review of #1029 (q1029-1 was still open when the dialog was closed in doubt), fixed on the same branch:
  - [x] q1029-1: an early payment whose answer is not known is kept per loan and person in this browser tab (`lib/thisTab.ts`, written before it is sent, taken away at sign-out). A reopened dialog, also after leaving the page, starts with "Check whether it was recorded" and the values that were sent. Closing in doubt reads the loan and its payments again. A file that was chosen is not kept: the page then says that it is missing and where to add it. Tests on both screens.
  - [x] q1029-7: the same for a new request, per employee. When his loans cannot be read before, nothing is sent. Who may file for him and not see his loans reads that it cannot be checked, and decides himself.
  - [x] q1029-8: the loan is read first, then the payments, and the next try goes with that version: a payment that arrives late makes the server refuse it. Test with a late payment.
  - [x] q1029-9: the employee stays locked while his request is in doubt, also after reopening.
  - [x] q1029-10, -11, -12: the button is named "Signed papers" with their number; "—" for the amount left before approval; Arabic plural of the installments.
  - [x] Found in the pictures: in a long form the warning was out of sight above the button; it is brought into sight now.
  - Checked at 79d4f9c8e: full web suite 276 files, 4986 tests passed; tsc, lint, build and bundle budget clean. Pictures ar/en, 1440/390 of the payment, the lost answer, the reopened dialog and what was found (not in the repo). Main (6f15e3810) was merged after that; tsc, lint and the loan and payroll suites were run again. Mock data only, no real server.
  - Open at that time, closed by the key slice below: the idempotency key on the server. Without it a request (not a payment) that arrives after the page looked could still be a second one. Two browser tabs do not know of each other's open request; for a payment the version protects.
- 2027-01-02 claude-web: one key per intended payment or request, branch `task/T-0279-s3-repeat-key-web` (on #1029 joined with #1030, and #1040). **API before web.**
  - [x] The key is made with the first try, kept with the unresolved attempt in this browser tab, sent with every retry, and gone with the answer. Two equal payments in a row are two (test).
  - [x] q1045-1, what the key covers: one attempt stays one in one tab and its copies, not across separately opened tabs. Two tabs opened on their own each make a key, so a request sent from both is two; for a payment the version of the schedule protects.
  - [x] `repeated: true` is said as "already recorded the first time", for a payment and for a request (on the page of the loan and in the employee's file).
  - [x] KEY_REUSED (something was changed while the first answer was unknown): the first one is looked up and shown; when it cannot be found, the dialog says so and sends nothing more.
  - [x] Who may file a request and not see the loans may now send it again: it is recorded once. The text says so.
  - [x] q1029-13: signing in takes away what another membership left in the tab. q1029-14: test that `logout` clears it. q1029-15: the reopened dialog says that the note and the file (for a request also the guarantors) are not kept.
  - Checks: in the daily report `2027-01-02_claude-web_T-0279-s3-repeat-key.md`. Mock data only; the server part is not compiled yet.
- 2027-01-02 claude-web: forgiving by hand, web part, branch `task/T-0279-s4-forgive-loan-web` (on #1045 joined with #1043). **Every api and every worker before this web**, and nobody uses the right before that (q1043-1).
  - [x] "Forgive the rest" in the employee's file and on the page of a loan, only for holders of `loans.loan.forgive`. The dialog says what is forgiven now, what a sent, approved or locked run (or one with an exported bank file) still takes, what sits in a run the reader may not see, which run must be calculated again, that the employee reads the reason and that it cannot be undone.
  - [x] Stage and installments FORGIVEN, the history, `forgiven` beside repaid and outstanding in the lists, the run's drawer and the report, never as paid; what is still open after a forgiving; the notice in both forms; the name of the right; the employee's own view (q1043-3).
  - [x] One key per forgiving, the lost answer is looked up, and a changed reason is said as not saved.
  - [x] The subtitle of the loans card on the pay items page no longer says that every loan is paid back (s3m-2).
  - [x] q1045-2, -3: a form that was changed while the first answer was unknown says what was not saved, also the file and for a request. q1045-4: who may not see the loans is told whom to ask. q1045-5: the page's address loses `?repeated=` once it was read. q1045-6: what a tab keeps belongs to the person and the membership.
  - [x] Review rows q1050-1 to -7: of several runs only the released part is said to be free; a run that could not be read is said as such, with a retry; the first reason counts, and another one is said to be not saved; the loan itself says that it was forgiven and which run to calculate again when the dialog was closed without an answer; several installments of one month; not offered when sent runs hold everything; another effect or note of a payment is said to be not saved, and its file still goes to it. Found with them: an upload that failed for an unknown reason was called "chosen for the changed payment". The Arabic text of the history has all its plural forms (red in CI before).
  - The web has no screen for the statement or the certificate (the PDF comes from the server), so nothing changed there.
  - Checks: in the daily report `2027-01-02_claude-web_T-0279-s4-forgive-loan.md`. Mock data only.
- 2027-01-02 (claude-web): q1050-8, own small PR: a forgiving that is found after a lost answer is said as it is known ("by what you sent first, or by somebody else meanwhile"), also when the recorded reason is another one. "The first time" is said only when the server knows the try by its key.
