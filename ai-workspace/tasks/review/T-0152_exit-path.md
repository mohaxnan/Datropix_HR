# T-0152 — Exit from notice to last paper

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Joining and leaving slice 2 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-research (rules, DONE 2026-12-21) → claude-db → claude-backend → claude-web (claude-ux reviews the S6 screens; no separate spec part) |
| Owner | claude-backend (S1) |
| Status | REVIEW — S1 merged (PR #596, 0074); S2 settlement server merged (PR #917, 0118), its exit-lines screen (PR #936) and the payment reversal server (PR #945, 0123) merged 2026-12-28; the reversal screen and S3–S6 open |
| Priority | P0 |
| Depends on | S1, S2, S4, S5: nothing open. S3 (clearance gate) needs T-0148 part A3 (exit plan + `CLEARANCE_OPEN`). Payment (S2) follows the method rules of T-0150 slice 1 (merged, 0056). T-0142b (refunds) slots into the settlement after S2 without changing this card. T-0154 B3 (custody at exit) is merged. |
| Reviewer | claude-security (S1, S4: access closing and reassignment) · claude-qa (S2, S3, S5, S6) · claude-db signs each migration |
| Branch | task/T-0152-<slice>, for example task/T-0152-s1-exit-case |
| Created / Started / Done | 2026-12-15 / 2026-12-21 (S1) / — |

## Goal
HR starts one exit case and follows it to the end: notice, clearance, settlement, payment, closed login. He prints
one sheet that shows everything the leaver is owed and has returned.

## What exists today (read at origin/main 9a99a689, migrations up to 0069)
- `eos_settlements` (0021, custody 0024): DRAFT → PENDING_APPROVAL (approvals type `eos_settlement`) → CONFIRMED,
  or CANCELLED; one open settlement per employee. `termination_type` is one of CONTRACT_END, EMPLOYER_TERMINATION,
  ART_80_DISMISSAL, ART_81_EMPLOYEE_EXIT, RESIGNATION, RETIREMENT, DEATH, FORCE_MAJEURE. Lines: award (Art. 84/85),
  leave pay (Art. 111), loans, custody charges. Wage base default = basic + housing + other (actual wage, T-0128);
  the crate README still says basic + housing: fix the README in S2.
- Not in the settlement: notice pay (Art. 76), unlawful-termination compensation (Art. 77), probation as a
  reason, mutual agreement, the Art. 87 cases, closure; no payment record; no due date (Art. 88).
- `people::employees::deactivate` sets INACTIVE + `end_date` and a TERMINATION event. It does not touch the login:
  `user_memberships.status` (`active` / `suspended`), `sessions` and `user_invites` stay as they were; direct
  reports (`employees.manager_id`), unit heads (`org_units.head_employee_id`, 0038), work location heads (0067),
  group managers (0068) and open approval steps (`approval_requests.assignee_membership_id`) still point at him.
- `jobs::NewJob::run_at` (one-off delayed job) and `jobs::schedule` (cron, Saudi offset) exist. `documents::render_pdf`
  (Typst, sealed world, bundled Arabic font) exists. T-0148 A3 plans the exit tasks (spec `ux/11-tasks.md` §8.2) and
  the gate `CLEARANCE_OPEN` with `eos.clearance.override`; today only custody blocks sending (409 CUSTODY_OUTSTANDING).

## Rules (source: `knowledge/saudi-labor-rules.md` §6–§7; law text S1, S2; regulation S5; read 2026-12-07 and 2026-12-17)

### Exit reasons (our list, from the law) and what each drives
`legal_reason` on the case. `settlement_type` = the value written to `eos_settlements.termination_type`
(new values added by S1 are marked +). Notice = R-NT rules below.

| `legal_reason` | Who ends it | Article | Award | Notice owed | Other | `settlement_type` |
|----------------|-------------|---------|-------|-------------|-------|-------------------|
| RESIGNATION | employee | 74(3 bis), 79 bis, 85 | Art. 85 scale: < 2 y none; 2–5 y 1/3; > 5 and < 10 y 2/3; ≥ 10 y full (R-EOS-04, R-EOS-05) | employee 30 days (indefinite) | resignation process R7 | RESIGNATION |
| RESIGNATION_FULL_AWARD | employee | 87 | full: female within 6 months of her marriage contract or 3 months of a birth; or force majeure on her / his side (R-EOS-06) | employee 30 days | HR records which case and its date | + RESIGNATION_ART_87 |
| EMPLOYEE_LEAVES_ART_81 | employee | 81 | full (R-EOS-07) | none | "all statutory rights"; Art. 77 too? Q16 | ART_81_EMPLOYEE_EXIT |
| EMPLOYER_WITH_NOTICE | employer | 74(3), 75 | full (R-EOS-11) | employer 60 days (indefinite, monthly pay) | — | EMPLOYER_TERMINATION |
| EMPLOYER_NO_VALID_REASON | employer | 77 | full | employer 60 days if not given (Q18) | compensation: contract amount, else indefinite 15 days' wage per year, fixed term the wage of the rest of the term, minimum 2 months' wage (TC-A77-01..03) | + ART_77_UNLAWFUL |
| DISMISSAL_ART_80 | employer | 80 | none (R-EOS-08) | none | the worker must have had the chance to object: date required | ART_80_DISMISSAL |
| PROBATION | either | 53, 54, 80(6) | none (R-PR-05) | none | still owed: days worked, leave pay pro rata (Q22), comp-OT leave, return ticket for a non-Saudi | + PROBATION |
| MUTUAL_AGREEMENT | both | 74(1) | full | as agreed | written consent of the worker (date required) | + MUTUAL_AGREEMENT |
| FIXED_TERM_END | — | 74(2) | full (Q19 when the worker declines renewal) | none (R-NT-05) | — | CONTRACT_END |
| RETIREMENT | — | 74(4) | full | none | — | RETIREMENT |
| FORCE_MAJEURE | — | 74(5) | full | none | — | FORCE_MAJEURE |
| CLOSURE | employer | 74(6)–(7 bis) | full | none | closure, end of the activity, bankruptcy order | + CLOSURE |
| DEATH_OR_INCAPACITY | — | 79 | full | none | dues go to the heirs: payment record names the payee as free text | DEATH |

`internal_reason`: a company list later; in S1 optional free text (≤ 200, HR only, never shown to the leaver or in
lists). `rehire_eligible`: optional yes / no / not said, HR only.

### Rules the server enforces
- **R1 Notice (R-NT-01..05, Art. 75).** Required notice: indefinite contract — employee 30 days, employer 60 days;
  fixed-term — none. A case may carry a longer notice (contract), never a shorter one without the reason being
  "notice paid instead" (R2). Contracts hold no "monthly or not" field today: all are treated as monthly pay and the
  case page says so (Art. 75(2) gives 30 days to both sides for non-monthly pay; open item for a later field).
- **R2 Notice not kept (R-NT-03, Art. 76).** `notice_given_days = last_working_day − notice_date` for both sides: the
  day the notice is given is not a day of notice (claude-orch 2026-12-28; it was `+ 1`), so told on the last working
  day = 0 days given. Shortfall = required − given (≥ 0). Employer short → settlement line `NOTICE_PAY` owed to the worker = shortfall × daily
  actual wage (/30, C2 convention). Employee short → line `NOTICE_OWED` deducted, shown, and HR must tick that it is
  set off against the dues (Art. 88 allows set-off of work-related debts; MEDIUM). Partial notice pays the missing
  part only (MEDIUM, R-NT-03).
- **R3 Notice-period rights (R-NT-04, Art. 78).** Employer notice: the case shows "one paid day a week to look for
  work" as information. No attendance change in this card.
- **R4 Award (R-EOS-01..13).** Unchanged formula in `eos::rules`; the reason maps to the award policy above. New
  policies: RESIGNATION_ART_87 → FULL, ART_77_UNLAWFUL → FULL, PROBATION → NONE, MUTUAL_AGREEMENT → FULL,
  CLOSURE → FULL. These go into `rules::default_rules()` and into a new rules version for existing companies, flagged
  `needs_verification` like the rest.
- **R5 Art. 77 compensation.** Line `ART_77_COMPENSATION` computed as in TC-A77-01..03 unless HR types the contract
  amount; both Art. 76 and Art. 77 lines may appear on one case (Q18 open: the case shows a warning
  `NOTICE_AND_COMPENSATION_BOTH`, HR confirms).
- **R6 Payment deadline (R-EOS-12, Art. 88).** `due_by = last_working_day + 7` when the employer ended it (employer
  reasons, closure, Art. 80, probation by employer), `+ 14` when the worker ended it (resignation, Art. 81, probation by
  worker). Neither side (death, retirement, fixed term, force majeure, mutual): `+ 7` (the stricter; Q-E3). Shown on
  the case and the sheet; overdue cases are listed for HR.
- **R7 Resignation process (R-EOS-10, Art. 79 bis).** The case records `resignation_submitted_on`. Deemed accepted
  on day 30 without a reply; the employer may defer acceptance up to 60 days by a reasoned notice given inside the
  30 days (`deferred_until` ≤ submitted + 60, reason required); the worker may withdraw within 7 days unless already
  accepted (withdraw = cancel the case, reason WITHDRAWN). A resignation dated in the future is not accepted as a
  future date (R-EOS-10): `resignation_submitted_on` ≤ today.
- **R8 Art. 80 objection.** DISMISSAL_ART_80 cannot be confirmed without `objection_heard_on` (the date the worker
  was told and could answer).
- **R9 Clearance gate (S3).** Sending the settlement for approval is blocked while a blocking clearance line is open
  (custody, loans, open requests, handover); `eos.clearance.override` may send with a reason (≥ 10 characters),
  shown as a badge. Confirmation of end of service stays a human decision (approvals).
- **R10 Access and handover on the last day (S4).** Access closes first, then the handover, then the status change.
  See S4.
- **R11 Only administrator.** A case of the company's only active holder of the admin role cannot be confirmed
  (`employee_id` LAST_ADMIN) until another member holds it.
- **R12 Cancel.** Up to and including the last working day; everything planned is undone (S4 job no-ops, draft
  settlement CANCELLED, plan tasks CANCELLED via the T-0148 event). After the last day: refused
  (`status` AFTER_LAST_DAY); rehire is another card. A settlement already CONFIRMED or a payment recorded blocks cancel.
- **R13 Last day moved.** Notice, shortfall, due date, settlement DRAFT and the planned job are recalculated; a
  settlement in PENDING_APPROVAL goes back to DRAFT (approval request cancelled by the engine). The case history shows
  old and new dates.

## Slices (each slice = one PR, one agent session; server first, then web)

### S1 — server: the exit case (claude-db → claude-backend)
- **Migration** (next number, reserved by orch; NOT 0070 / 0071, which are in flight):
  - `exit_cases` (tenant-owned, RLS FORCE + `tenant_isolation` policy as 0021): `id`, `tenant_id`, `employee_id`
    (composite FK), `initiated_by` (EMPLOYEE / EMPLOYER / BOTH / NONE), `legal_reason` (CHECK list above),
    `internal_reason` text ≤ 200, `rehire_eligible` boolean NULL, `notice_date` date, `last_working_day` date,
    `notice_required_days` int, `notice_given_days` int, `resignation_submitted_on` date, `deferred_until` date,
    `deferral_reason` text, `objection_heard_on` date, `consent_on` date, `art87_case` (MARRIAGE / BIRTH /
    FORCE_MAJEURE) + `art87_date`, `takeover_employee_id` uuid NULL (composite FK), `access_ends` (END_OF_LAST_DAY /
    ON_CONFIRM), `status` (DRAFT / IN_PROGRESS / COMPLETED / CANCELLED), `settlement_id` (composite FK to
    `eos_settlements`), `version` int, `cancel_reason`, timestamps, `created_by_membership_id`. One open case per
    employee (partial unique index `status IN ('DRAFT','IN_PROGRESS')`). CHECKs: `last_working_day >= notice_date`;
    DISMISSAL_ART_80 confirmed ⇒ `objection_heard_on` NOT NULL (trigger on status change); status moves only
    DRAFT → IN_PROGRESS / CANCELLED, IN_PROGRESS → COMPLETED / CANCELLED (trigger, like 0021).
  - `exit_case_events` insert-only history (who, when, what changed: dates, reason, status), RLS.
  - `eos_settlements.termination_type` CHECK widened with the + values of the table; new nullable `exit_case_id`.
  - Isolation probes for both tables in `backend/crates/db/tests/isolation.rs`.
- **Endpoints** (contract first; permissions `eos.exit.read`, `eos.exit.manage` new, seeded to `hr_admin`; rows in
  `permission_matrix.rs`):
  - `POST /v1/eos/exit-cases` `{employee_id, initiated_by, legal_reason, notice_date, last_working_day,
    internal_reason?, rehire_eligible?, resignation_submitted_on?, objection_heard_on?, consent_on?, art87_case?,
    art87_date?, notice_days?}` → `ExitCase` with computed `notice_required_days`, `notice_shortfall_days`,
    `due_by`, `deemed_accepted_on` (resignation), `warnings[]`. 409 `employee_id` OPEN_CASE.
  - `GET /v1/eos/exit-cases?status=&employee_id=&cursor=` (list of open exits), `GET /v1/eos/exit-cases/{id}`
    (with `events[]`), `GET /v1/people/employees/{id}/exit-case` (the open one or 404) for the profile.
  - `PATCH /v1/eos/exit-cases/{id}` `{version, …same fields}` (R13; 409 STALE_VERSION).
  - `POST /v1/eos/exit-cases/{id}/confirm` `{version}` → IN_PROGRESS; creates (or recalculates) the settlement DRAFT
    with the mapped `termination_type` and `exit_case_id`; R8, R11 checks.
  - `POST /v1/eos/exit-cases/{id}/cancel` `{version, reason}` (R12).
- **Ready parts**: `eos::settlements` create / recalculate (call, do not copy), `eos::rules` award policy,
  `approvals` for the settlement as today, `audit::record`, `kernel::field_error`, `chrono`.
- **Tests**: notice per reason (R1); shortfall both sides (TC-NT-01: resigned 2026-12-01 for 2026-12-11, 10 of 30 days
  kept, 20 missing = 6,000.00; TC-NT-02: told on the last working day, 0 of 60 given, 60 days = 18,000.00); due date per side (R6); resignation
  deemed accepted / deferral cap / withdraw within 7 days (R7); Art. 80 without objection date refused; last admin
  refused; one open case; moved date recalculates the DRAFT; another company's case id gives 404.
- **Acceptance**: card step 1 via the API; existing settlements without a case read and confirm as before (test).
- **File locks**: `backend/migrations/<S1 number>`, `backend/crates/eos/**`, `backend/crates/access/**` (only the
  "last admin" read, if not public already), `backend/bins/api/src/routes/eos.rs`,
  `backend/bins/api/src/routes/people.rs` (one route), `backend/bins/api/tests/permission_matrix.rs`,
  `backend/crates/db/tests/isolation.rs`, `contracts/openapi.yaml`, `packages/api-client/src/**`.

### S2 — server: settlement lines and the payment record (claude-db → claude-backend)
- **Migration**: `eos_settlements` ADD `notice_pay bigint NOT NULL DEFAULT 0`, `notice_owed bigint NOT NULL DEFAULT 0`,
  `compensation bigint NOT NULL DEFAULT 0` (halalas, ≥ 0); replace `eos_settlements_net_check` with
  `net = award + leave + notice_pay + compensation − loans − custody − notice_owed` (find the constraint by its
  definition, as 0024 did); freeze the new columns after DRAFT in `eos_settlements_check_status()`.
  `eos_settlement_payments` (RLS): `settlement_id` UNIQUE (one payment per settlement: pressing twice = 409
  `ALREADY_PAID`, and an `Idempotency-Key` header returns the first result), `paid_on`, `method` / `reference` /
  `method_reason` with the SAME checks as `payroll_salary_places` (0056: reference unless cash, reason unless bank
  transfer), `payee_note` (heirs), `recorded_by_membership_id`, `recorded_at`. Only for CONFIRMED settlements
  (trigger). Isolation probe.
- **Endpoints**: settlement responses add the three lines, `due_by`, `payment`; `POST
  /v1/eos/settlements/{id}/payment` `{paid_on, method, reference?, method_reason?, payee_note?}` (`eos.settlement.manage`);
  cash and cheque follow whatever T-0150 allows at that time (today: written reason; see `saudi-labor-rules.md` §14 7a —
  the cash rule is being tightened there, not here).
- **Rules**: R2, R4, R5, R6. Fix the `eos` README wage-base line.
- **Tests**: TC-NT-01, TC-NT-02, TC-A77-01..03, TC-EOS-01..10 still green, TC-PR-03 (probation after 75 days on
  6,000.00: award 0; leave 75 days x 21/365 = 4.31507 days, shown 4.31, paid on the exact days and rounded once on the
  money = 863.01); payment twice → one row; refunds and loans settled once (existing `loans::settlement` test extended; T-0142b
  adds discipline refunds later).
- **File locks**: `backend/migrations/<S2 number>`, `backend/crates/eos/**`, `backend/bins/api/src/routes/eos.rs`,
  `backend/crates/db/tests/isolation.rs`, `contracts/openapi.yaml`, `packages/api-client/src/**`.

### S3 — server: clearance gate from the exit plan (claude-backend; after T-0148 A3 merges)
- No migration of its own (A3 owns the plan tables).
- Confirming a case (S1) publishes the outbox event that starts the exit plan (`record.state_changed` with
  `record_type = exit_case`), instead of "settlement DRAFT created"; cancelling it publishes `cancelled: true`
  (A3 cancels the open tasks). Coordinate the one-line change in A3's seed with the A3 owner.
- Settlement submit uses A3's `CLEARANCE_OPEN` gate (R9) in addition to today's custody gate; the case returns
  `clearance: {done, total, open_lines[]}` for the strip «إخلاء الطرف: n من m».
- **Tests**: card steps 2–3 (laptop + loan block, then clear); override with reason; cancel closes the tasks.
- **File locks**: `backend/crates/eos/**`, `backend/crates/tasks/**` (seed line only, with the A3 owner's agreement),
  `contracts/openapi.yaml`, `packages/api-client/src/**`.

### S4 — server: the last day — close access, hand over, set inactive (claude-backend; claude-security reviews)
- **Migration**: `exit_case_handover` (RLS): one row per thing to move, planned at confirm and shown before it runs:
  `kind` (DIRECT_REPORT / UNIT_HEAD / LOCATION_HEAD / GROUP_MANAGER / APPROVAL_STEP / DELEGATION), `target_id`,
  `to_employee_id`, `done_at`, `error`. Isolation probe.
- **Job** `eos.exit.last_day` (worker): enqueued at confirm with `NewJob::run_at` = the end of the last working day
  (23:59 Asia/Riyadh, UTC+3) or at once when `access_ends = ON_CONFIRM`; payload `{case_id, last_working_day}`. The
  handler re-reads the case and does nothing when it is not IN_PROGRESS or the date changed (R12, R13). A daily
  cron sweep (`jobs::schedule`, 00:30 Riyadh) runs any IN_PROGRESS case whose last day has passed (safety net).
  Order, each step idempotent, each in its own transaction:
  1. **Access** (identity / access): membership of THIS company → `suspended`; every session of that membership
     revoked (`identity::store::revoke_session_in` per session, or one new `revoke_sessions_of_membership`); open
     `user_invites` for him in this company revoked. The Keycloak account and other companies' memberships are not
     touched. Access first: a failure later never leaves him signed in.
  2. **Handover**: direct reports' `manager_id` → takeover person (none named → the leaver's own manager; none → left
     empty and listed for HR); unit, location and group manager roles → takeover; open approval steps assigned to his
     membership → the takeover's membership (new `approvals` function `reassign_open(from, to, reason)` with history
     rows); his delegations revoked (`approvals::delegations::revoke`).
  3. **Status**: `people::employees::deactivate` with `end_date = last_working_day`; case → COMPLETED.
  Failures: retried (`jobs::Retry`), then an alert to HR (`alerts`) naming the step; access already closed.
- **Tests**: after the job, the old session token gets 401, a new login to this company is refused, an invite link
  is refused (card acceptance); his team's pending request waits on the takeover person; moved date → old job no-op;
  running the job twice changes nothing; another company's membership of the same user still works.
- **File locks**: `backend/migrations/<S4 number>`, `backend/crates/eos/**`, `backend/crates/identity/**` (close
  access), `backend/crates/access/**` (membership status), `backend/crates/people/**` (manager, heads),
  `backend/crates/approvals/**` (reassign), `backend/bins/worker/**`, `backend/crates/db/tests/isolation.rs`,
  `contracts/openapi.yaml`, `packages/api-client/src/**`.

### S5 — server: the leaver sheet (claude-backend)
- `GET /v1/eos/exit-cases/{id}/sheet.pdf` (`eos.exit.read`): one Typst layout in `crates/eos` rendered by
  `documents::render_pdf` (no tenant markup; data as inputs): employee and contract facts, reason and article,
  notice and last day, last month's wage (from the payroll run of that month if it exists, else "paid in the payroll
  of <month>"), leave days paid, award with the years and fraction, notice and Art. 77 lines, deductions (loans,
  custody, notice owed), net, due date, payment (date, method, reference), custody returned (from `custody`
  clearance), and signature boxes for HR and the leaver. Arabic first, Hijri date beside Gregorian
  (`knowledge/dates-convention.md`).
- **Tests**: renders for each reason group; no personal data in logs; another company's id → 404.
- **File locks**: `backend/crates/eos/**`, `backend/bins/api/src/routes/eos.rs`, `contracts/openapi.yaml`,
  `packages/api-client/src/**`.

### S6 — web: case page, list of exits, sheet (claude-web; claude-ux reviews)
- From `EmployeeProfilePage.tsx`: «إنهاء الخدمة» opens a case form (reason first, then the fields the reason needs:
  resignation dates, objection date, consent date, Art. 87 case). Case page: steps strip (notice → clearance →
  settlement → payment → access closed), the computed notice, shortfall and due date with the article, takeover
  person picker, handover preview (S4 rows), cancel with reason, history. `/eos/exits`: open cases with last day,
  due date and overdue flag. Payment dialog. "Print the leaver sheet" button (S5).
- **File locks**: `web/src/modules/eos/**`, `web/src/modules/people/EmployeeProfilePage.tsx`, `web/src/mocks/eosHandlers.ts`,
  the eos and people i18n files.
- **Acceptance**: card steps 1–6 on the demo; ar / en in step; phone width; mocks answer like the server; module README.

### Additions from the deep read of 2026-12-25 (open slices only; S1 in review is not changed)
evidence: private repo, indexed in its README.md

**S4 — wider check of what the leaver holds, before confirm.** The handover preview becomes a counted list by kind,
and HR names a takeover person **per kind** (one person for all stays the quick choice):
- already planned: direct reports, head of a unit, head of a work location, manager of a group, open approval steps,
  his delegations; last company owner (R11);
- added: head of an area and of a business unit (when T-0249 S1 / S2 exist); requests waiting for his decision and
  tasks assigned to him (counts, with the list); a chain step that names him as a person; a task rule that names him
  as the default doer; an attendance review or pay-run duty he holds for a pay group (T-0250); a bank account that
  names him as an authorised person (T-0261 S1).
- `exit_case_handover.kind` gains the matching values. Which kinds block the confirm when no takeover is named is a
  company setting; the last company owner always blocks.

**S6 — case page and list.** Case page sections: contract block; the legal reason with its article, and the company
reason apart (T-0259 S1); state of the exit plan (T-0258) with a progress figure (closed gating tasks out of all);
settlement summary (earnings, leave pay, award, loans, other additions, other deductions) shown only to holders of
the settlement read right, others see its state only. List of exits: a counter per state, quick filters (leaving
this month, overdue, clearance open, settlement not paid), clearance progress and settlement state per row; the
amount column only with the settlement right.

**S2 — kept for the sheet.** The settlement stores, per line, the wage base and the days it used, so the traceable
sheet of T-0259 S3 can show them without recomputing.

**To decide before S3 / S4 (claude-orch; then claude-qa checks S1 against it):** (a) a case with no exit plan may be
confirmed, with a reason (T-0258 S1 "no plan"); (b) the case completes when the last-day job has run, while the
settlement may still be unpaid: the steps strip keeps "payment" open and the list keeps the row under "settlement
not paid"; (c) the access end stays its own choice, apart from the last working day (`access_ends`, built in S1).

### First web item after 2 January 2027: confirm the exit lines
**Built 2026-12-28 (claude-web), in review: branch `task/T-0152-web-exit-lines`; the Owner asked not to wait for January.**

Order: this screen first, then the reversal record (next section). No server work is needed for it; the endpoint is
in PR #917.

- **What.** A screen for `PUT /v1/eos/settlements/{id}/exit-lines` (`eos.settlement.manage`; contract in
  `contracts/openapi.yaml`, handler in `backend/bins/api/src/routes/eos.rs`, service
  `eos::settlements::resolve_exit_lines_of`). On a DRAFT settlement of an exit case HR needs to:
  - see the worker's notice debt (`exit.notice_owed_calculated`, days and wage beside it) and confirm that it is set
    off against the dues (`deduct_notice_owed`);
  - confirm that both the notice pay and the Art. 77 compensation are due when the settlement carries both
    (`confirm_notice_and_compensation`);
  - type the compensation amount the contract fixes (`contract_compensation`), for type ART_77_UNLAWFUL.
- **What fails today without it.** The worker's notice debt is shown (warning NOTICE_OWED_NOT_DEDUCTED) but never
  deducted, and a settlement with both the notice pay and the Art. 77 compensation cannot be sent at all (409
  NOTICE_AND_COMPENSATION_BOTH on submit). Nobody can do either from the web.
- **Also in this item.**
  - Hide "change terms" on a settlement that has `exit` (the server answers 409 `last_working_day` /
    `termination_type` TERMS_FROM_EXIT_CASE); point to the exit case instead.
  - Handle 409 `exit_lines` CONFIRMATION_OUTDATED on submit: nothing was sent and nothing was stored; recalculate
    (`POST .../recalculate` without terms), show the new amounts, ask HR to confirm the exit lines again, then send.
  - Texts for both codes (T-0116 q917-5). The leave line can be a few halalas above shown days x rate: do not
    recompute it on the page.
- **Refusals to show** (400): `contract_compensation` OUT_OF_RANGE / NOT_FOR_TYPE, `deduct_notice_owed`
  NOTHING_OWED, `confirm_notice_and_compensation` NOT_BOTH_LINES; 409 NOT_DRAFT.
- **Needed before** a customer uses settlements for exits with a notice debt or Art. 77 (T-0116 o917-8).

### Reversal of a wrong settlement payment: server BUILT (2026-12-28, branch `task/T-0152-payment-reversal`, migration 0123)
**What it does.** `POST /v1/eos/settlements/{id}/payment/reversal` `{payment_id, reason, idempotency_key}`, right
`eos.settlement.manage`, never on one's own settlement. The payment row and the reversal both stay; the settlement stays
CONFIRMED and is unpaid; the right payment is recorded with the existing endpoint.

**Answers to the open questions below.** 1: a separate insert-only table. 2: neither a status column nor a counting
trigger: the new payment names the reversal it replaces, and a unique key over (settlement, reversal) with NULLs equal
lets in one payment per reversal. 3: the right that records a payment; the person who recorded it may reverse it. 4: a
reversal does not reopen the settlement, and money that comes back is out of scope. 5: free-text reason only, no reason
code; the audit has the ids, amount, date and method. 6: the key of a reversed payment answers KEY_REUSED.

**Who else reads "paid".** Only the settlement (read, list, document). Exit case status, reports, exports, loans and
custody do not read the payment: loans and custody are settled when the settlement is confirmed. So a reversal has no
money effect to undo elsewhere, and no refusal for that was needed. A later reader (leaver sheet S5, a task event) must
count only `payment`, never `payment_reversals`.

**Also in this slice.** q917-6: warning `NOTICE_CONFIRMATION_TAKEN_BACK`; it stays until the next `PUT …/exit-lines`, and
`submit` answers 409 `exit_lines` CONFIRMATION_OUTDATED while a debt is left. q917-2: warning `PAID_BEFORE_LAST_DAY`.
q917-10: optional seen amounts on `PUT …/exit-lines`.

**What claude-web needs.**
- Reverse a payment: a button on a paid settlement for `eos.settlement.manage`, a dialog with a required reason (10 to
  300 characters) that says no money moves, `payment_id` = `payment.id`, one key per opened form. Codes: 400 `reason`
  REQUIRED / LENGTH, `settlement_id` OWN_SETTLEMENT, `payment_id` NOT_FOUND; 409 `payment_id` ALREADY_REVERSED,
  `idempotency_key` KEY_REUSED. On the last three read the settlement again.
- Show `payment_reversals` (oldest first) as history with the old payment, reason, who and when. "Paid" = `payment` only.
- Texts (ar, en) for the warnings NOTICE_CONFIRMATION_TAKEN_BACK and PAID_BEFORE_LAST_DAY. Until then the settlement page
  shows the bare code.
- The first warning also needs a way to answer when nothing is owed any more: the exit-lines form is hidden then, and
  only a save with `deduct_notice_owed: false` clears it. It does not stop sending in that case.
- Send `seen_notice_owed` (= `exit.notice_owed_calculated`, 0 without one), `seen_notice_pay`, `seen_compensation`; on 409
  AMOUNTS_CHANGED offer the recalculation. Only after the server is live: the release before refuses unknown fields.

The handoff this slice was built from follows, kept as written.

### Handoff: reversal of a wrong settlement payment
A handoff for whoever builds it without having seen slice S2. Nothing of it is built; no code for it is in PR #917.

- **Why.** A recorded settlement payment can never be corrected today (T-0116 q917-1): a wrong date, method or
  reference, or a payment recorded on the wrong settlement, stays for ever. This has to land before any company uses
  settlement payment.
- **What exists (S2, migration `backend/migrations/0118_settlement_exit_lines_and_payment.sql`, part 2).**
  - Table `eos_settlement_payments`: tenant table, RLS enabled and forced, INSERT and SELECT only for the runtime
    roles (no UPDATE, no DELETE grant).
  - One per settlement: `CONSTRAINT eos_settlement_payments_one_per_settlement UNIQUE (tenant_id, settlement_id)`;
    one per key: unique index `eos_settlement_payments_key (tenant_id, idempotency_key)`.
  - Trigger `eos_settlement_payments_check` (AFTER INSERT): the settlement is CONFIRMED and the amount is its net.
    Trigger `eos_settlement_payments_frozen` (BEFORE UPDATE): a payment row never changes.
  - Service `backend/crates/eos/src/settlement_payments.rs` (`record`, audit action `eos.settlement.payment_record`;
    409 `status` NOT_CONFIRMED, `payment` ALREADY_PAID, `net_amount` NOTHING_TO_PAY, `idempotency_key` KEY_REUSED;
    400 `settlement_id` OWN_SETTLEMENT; method rules of salary payments). The settlement read shows it as `payment`
    (`backend/crates/eos/src/settlements.rs`).
  - Endpoint `POST /v1/eos/settlements/{settlement_id}/payment` in `backend/bins/api/src/routes/eos.rs`, contract in
    `contracts/openapi.yaml`, permission `eos.settlement.manage`.
  - Tests: `backend/crates/eos/tests/settlement_exit_payment_db.rs` (`a_confirmed_settlement_is_paid_once`,
    `nobody_records_his_own_payment`); harness rows in `backend/crates/db/tests/common/mod.rs`,
    `backend/crates/db/tests/isolation.rs` (`OWN_INSERT_REFUSED`) and `tests/isolation/src/{registry,fixture}.rs`.
- **Open questions, each with a recommendation (to be decided by claude-orch / the Owner, not decided here).**
  1. The shape. Recommended: a separate insert-only table of reversals (one row per reversed payment: payment id,
     reason code, free-text reason, who, when), never an UPDATE or DELETE of the payment, so the frozen trigger and
     the "never changed" rule stay. Alternative: a `reversed_at` column on the payment, which needs the frozen
     trigger opened for that one column and loses the "row never changes" guarantee.
  2. How one-per-settlement allows the new, correct payment. Recommended: replace the UNIQUE constraint by a rule
     "at most one payment that is not reversed" (a partial unique index needs the state on the payment row, so
     either a narrow status column set only by the reversal trigger, or a trigger that counts un-reversed payments).
     The AFTER INSERT check and the service's ALREADY_PAID answer must read the same rule. Say what the settlement
     read shows: the live payment as `payment`, the reversed ones as history.
  3. Who may reverse. Recommended: the same right as recording, never on one's own settlement (as OWN_SETTLEMENT
     today), with a required reason. Whether the person who recorded the payment may reverse it himself, or a second
     person must, is a product decision; no fixed approver is assumed anywhere.
  4. R12 (cancel). Today a CONFIRMED settlement cannot be cancelled, nor its exit case, so a paid one cannot. Decide
     whether a reversal changes that (recommended: no; a reversal corrects the record of the payment, it does not
     reopen the settlement) and what happens when the money really went out and comes back (out of scope here, or a
     second reason code).
  5. Audit and screen. Recommended: one audit entry per reversal with ids, amount, method and reason code, never the
     reference, the free-text reason or the note (as the payment); the screen shows "paid" only for a live payment
     and lists reversed ones with who and when; `due_by` warnings count a settlement with only reversed payments as
     unpaid.
  6. Idempotency of the reversal and of the payment that follows it (a reversed payment's key must not answer a new
     payment with the old result).
- **Built with this slice: T-0116 q917-6.** A recalculation or a change of the case can take back a deduction HR
  had confirmed. Sending is refused only when the recalculation inside `submit` itself takes it back (409
  CONFIRMATION_OUTDATED). When it was taken back earlier (by `recalculate`, or by a change of the exit case) and HR
  then sends without confirming again, the settlement goes out without the deduction and only the general warning
  NOTICE_OWED_NOT_DEDUCTED says so. Sending must stop with a clear message that an earlier confirmation was taken
  back (the row has to remember that a confirmation was withdrawn, until HR confirms again or says the debt is not
  deducted). Open question with a recommendation: a column "confirmation withdrawn at" on the settlement, cleared
  by the next `PUT .../exit-lines`; submit refuses while it is set.
- **Tests it must have.** Reverse then record again: exactly one live payment, the net is counted once in every
  read and report; reverse twice refused; a second live payment refused in the service and in the database (two
  transactions at the same time too); reversal of another company's payment gives 404 and is refused by RLS; nobody
  reverses on his own settlement; reason required; the audit carries no reference or free text; the old key does
  not replay; a payment row still refuses UPDATE and DELETE; migration test over existing payments (all stay live);
  db and isolation harness rows for the new table.
- **Migration number.** Ask claude-orch; do not take one.
- **Stay out of** `backend/crates/payroll/src` (wide edits of another PR are on their way there).

## Out (do NOT do here)
A second pay run in the same month (payroll slice 4); signed files (T-0111); talking to government services (Qiwa,
GOSI, Mudad, Muqeem); rehire; a company list of internal reasons; medical insurance removal; return-ticket booking
(the ticket cost of a non-Saudi, Art. 40(1), is a settlement line HR may type — later); the unpaid-leave suspension
effect on service (Q9).

## How an HR person tries it (invented data only)
1. Start an exit for an invented manager who holds a laptop and has a loan.
2. Try to confirm the settlement: stopped, with the open items named.
3. Receive the laptop and settle the loan: the stop is gone.
4. Name the person who takes over his team, confirm, and record the payment.
5. Print the leaver sheet: last days, leave, award, deductions, net and payment.
6. On the last day his login no longer works and his team's requests wait for the new manager.

## States and error cases
- Last day moved: notice, settlement and planned steps are recalculated and the change is shown (R13).
- The person is the company's only administrator: HR must name another before the exit is confirmed (R11).
- No takeover person chosen: reports go to his manager, and HR sees it (S4).
- A job that fails on the last day is retried and shown to HR; access is closed first (S4).
- Resignation withdrawn within 7 days: the case is cancelled with reason WITHDRAWN (R7).

## Open legal questions (do not guess; existing numbers from `saudi-labor-rules.md` §13)
- **Q8** service fraction (days / 365 or years + months + days) and exactly 5.00 years on resignation (1/3 our reading).
- **Q16** Art. 81 exit: is Art. 77 compensation due on top of the full award?
- **Q17** partial-month wage on leaving: / 30 or / days of the month.
- **Q18** unlawful termination without notice: are both Art. 76 notice pay and Art. 77 compensation due?
- **Q19** worker declines to renew a fixed-term contract: full award or the resignation scale?
- **Q21** does Art. 79 bis "all his rights" change the Art. 85 resignation scale? (We read: no.)
- **Q22** probation exit: is pro-rata annual-leave pay owed? (We read: yes.)
- **Q-E1** (new) employee leaves without keeping notice: may the employer set off the Art. 76 amount against the final
  dues without the worker's written consent (Art. 88 set-off vs Art. 92/93 limits)? Product: shown, HR confirms.
- **Q-E2** (new) does the Art. 88 deadline run from the last working day or from the end of the notice when the
  employer releases the worker early (Art. 78)? Product: from the last working day.
- **Q-E3** (new) Art. 88 deadline when neither side ended it (death, fixed-term expiry, retirement, force majeure):
  1 or 2 weeks? Product: 1 week (the stricter).
- **Q-E4** (new) are end-of-service dues paid through the wage protection channel (Mudad) like wages, and does the
  bank-only rule apply to them? Product: same method rules as salaries (T-0150).
- **Q-E5** (new) Art. 79 bis: may the employer accept a resignation earlier than 30 days and set an earlier last day
  than the worker's notice? Product: yes with the worker's written consent date (`consent_on`).

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] After the last day no session, token or invitation of that person works (test, S4).
- [ ] A payment is recorded once, even when pressed twice (S2).
- [ ] Refunds and loans are settled once, in payroll or in the settlement (test, S2; refunds with T-0142b).
- [ ] S4 (added 2026-12-25): a leaver who is a named chain step, a default task doer and a bank authorised person shows
      three counted kinds; confirm is refused while a blocking kind has no takeover and says which; after the last day
      none of the three still points to him (test).
- [ ] S6 (added 2026-12-25): a reader without the settlement right gets no amount from the case page or the list API
      (test); each list counter equals its filtered list.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the
      module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result: S1 — `cargo check -p eos --features openapi --tests` (CARGO_INCREMENTAL=0, shared target) compiled after
  one test fix; contract lint (`lintContract`) clean; `npm run generate` regenerated the client. The DB tests
  (`crates/eos/tests/exit_cases_db.rs`, 7 tests), the unit tests (`exit_rules`, `rules`), the isolation suite, the permission
  matrix and the contract drift check run in CI (not locally: disk and the shared build lock).
  2026-12-23 final round: `cargo fmt --check` clean, `cargo clippy -p eos --tests -D warnings` clean (shared t0239 target,
  CARGO_INCREMENTAL=0); full proof = CI at the pushed head (rust, isolation, node, ci-gate). 0074 hash unchanged `9e0c821e013b1e79`.
  S2 (2026-12-28, branch `task/T-0152-s2-settlement-payment`, migration 0118, local Postgres 17 throwaway cluster):
  `cargo nextest` eos 101 of 101 (6 new DB tests in `settlement_exit_payment_db.rs`, unit tests in `exit_lines`,
  `settlement_payments`, TC-PR-03 in `rules`), loans 29, custody 36, reports 72, db 108 of 110 (the 2 red are the
  gapless-number tests, red until 0115-0117 merge), api `permission_matrix` + `money_types` 10 of 10; isolation suite,
  fmt, workspace clippy, contract `ci` and web typecheck: see the daily report of 2026-12-28 (claude-backend, T-0152-s2)
  for the final figures at the pushed head.
- Screenshots / logs: none (server slice).

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-21 claude-research: made build-ready (orch brief). Rules checked against `knowledge/saudi-labor-rules.md`
  §6–§7 (official texts read 2026-12-07 / 2026-12-17); code read at 9a99a689 (migrations ≤ 0069). Slices S1–S6, rules
  R1–R13, 13 exit reasons from the law, open questions Q8 Q16–Q19 Q21 Q22 + Q-E1..Q-E5. The claude-ux spec part is
  folded into S6 review. Docs only; nothing built or run.
- 2026-12-21 claude-backend: S1 built on branch task/T-0152-s1-exit-case (worktree `.claude/worktrees/t0152-s1`), migration
  0074 (number given by claude-orch; merges after 0070–0073; claude-db sign-off needed). Choices inside the slice (review them):
  (a) the case → settlement link lives ONCE, in `eos_settlements.exit_case_id` (no `exit_cases.settlement_id`: no circular FK;
  a case may have a cancelled and a new settlement); (b) "a new rules version for existing companies" is done on READ:
  `EosRules::complete_awards` gives a version stored with 8 types the law's policy for the 5 new ones and flags it
  `needs_verification` (eos_rules is append-only; a POST of a version with fewer types is completed the same way);
  (c) "admin" in R11 = the company-wide OWNER role (the role that manages roles), 409 `employee_id` LAST_ADMIN, advisory
  owner-set lock shared with role removal; (d) a sent settlement (PENDING_APPROVAL) blocks a moved last day / reason and a
  cancel with 409 SETTLEMENT_PENDING (take the approval request back first) — the automatic PENDING → DRAFT of R13 needs an
  engine call and is left to a later slice; (e) a DRAFT case may be cancelled after its last day (nothing was planned), an
  IN_PROGRESS one not (AFTER_LAST_DAY); (f) cancel takes a code `reason` (WITHDRAWN / DECIDED_OTHERWISE / ENTERED_IN_ERROR)
  + optional `note`; (g) open questions Q-E1..Q-E5 are named constants in `crates/eos/src/exit_rules.rs`; (h) contract type
  is read from `people::overview::facts` (current contract), no people change. Outside the lock list, additive: `access::roles::
  is_only_active_owner`, two `access/catalog.rs` rows, `reports/src/request_words.rs` words of the 5 new types, db
  `TENANT_TABLES`, `tests/isolation` registry/fixture/probe value, restore-drill seed, `bins/api/src/routes.rs`. For claude-web
  (S6): names of `eos.exit.*` in `packages/i18n/locales/*/roles.json` and labels of the 5 new `TerminationType` values.

- 2026-12-21 claude-backend: claude-db signed 0074 (hash `9e0c821e013b1e79`, SQL untouched since; hash + rollback in AREA row and PR
  body). claude-security approved #596; fixed in code: s596-1 (an owner with a DRAFT / IN_PROGRESS exit case of his own is not
  counted as "another owner" in `is_only_active_owner` and `active_owners_except` — confirm and owner-role removal; stricter than
  "not yet past the last day": an IN_PROGRESS owner past his last day has left and also does not count), s596-4 (403 `employee_id`
  SELF_EXIT_CASE on create / PATCH / confirm / cancel of one's own case; his own internal reason hidden from him). Tests
  `two_leaving_owners_cannot_confirm_each_other_out`, `nobody_handles_his_own_exit_case`. s596-2/3/5 → T-0116. CI fixes: isolation
  sql3 no-op UPDATE bumps `version` on `public.exit_cases` (VERSION_GUARDED), rustfmt, `EosRules.awards` propertyNames +5, web mock
  `ALL_TERMINATION_TYPES` (calculator list unchanged), `eos.exit.*` labels in `packages/i18n/locales/*/roles.json`.
- 2026-12-23 claude-backend: final round on PR #596. Merged origin/main 3888e347 (0071-0073 in; gapless red closed). db
  `TENANT_TABLES` = 117 (counted: 115 on main + exit_cases + exit_case_events); isolation fixture / registry / sql_layer conflicts
  kept both sides (T-0242 punch probes + ExitCase). AREA.md 0074 row moved after 0073. CI fix: static scan I-SQL-10 —
  `exit_cases::load` used a run-time-chosen `&str` variable as query text; now two UPPER_CASE constants, one `sqlx::query` per
  branch. 0074 SQL untouched (hash `9e0c821e013b1e79`). Isolation sql7 failed once at cc30f6a0 on a seed collision
  (`time_policies_position_unique`: registry positions are `1 + md5(tag) % 999`, can hit the seeded position 1) — a test
  flake in claude-qa's area, not this PR.
- 2026-12-25 claude-research (for claude-orch): additions to the open slices S2 / S4 / S6 and three points to decide, from the deep read of 2026-12-25. S1 (in review) untouched. Docs only; nothing built or run.
- 2026-12-28 claude-backend: S2 server built (draft PR, migration 0118, claude-db sign-off pending; claude-qa reviews).
  Built as the card says, plus what its rules need and its text does not list: (a) `PUT /v1/eos/settlements/{id}/exit-lines`
  for HR's two confirmations (R2 set-off of the worker's notice debt; R5 both Art. 76 and Art. 77 lines) and the typed
  contract compensation, with three columns for them and two CHECKs (never deducted without confirmation; never both
  notice sides); (b) the idempotency key is a body field `idempotency_key`, as salary payments do it, not a header;
  (c) the payment is the whole net, refused when the net is not above zero; (d) the payment trigger runs AFTER INSERT so
  a settlement made in the same statement is checked too. New response fields are optional in the contract, so the web
  typecheck stays green until S6. A CONFIRMED settlement already blocks cancelling it and its case, so R12 needed no
  new code (tested). Legal rules stay `needs_verification`. Open questions for claude-orch (not decided here):
  1. TC-NT-02 expects 60 days of notice pay; R2 counts the day of the notice as given (minimum 1), so a worker told on
     his last day gets 59 days (17,700.00, not 18,000.00).
  2. TC-PR-03 expects leave pay 863.01; the balance is kept in hundredths of a day (4.32 × 200.00 = 864.00).
  3. Art. 81 exit with Art. 77 compensation (Q16): not built. 4. Mutual agreement with a notice shortfall: nobody pays,
     as S1 has it. 5. HR can confirm that both lines are due, but cannot say "only one is due" (he would change the
     reason or type the amount). 6. A settlement with net 0 or below can never be marked paid. 7. A wrong payment
     record cannot be corrected (no undo, by the card's "one payment"). 8. `paid_on` has no lower bound. 9. A settlement
     without an exit case has no `due_by`. 10. Its Art. 77 compensation is still calculated from the type alone.
     11. The fixed-term rest is counted as calendar months × 30 + days. 12. No task-engine event on payment.
  Outside the card's file locks, needed by the new table and endpoints (brief of claude-orch): db `tests/common/mod.rs`,
  `tests/isolation/**`, restore-drill seed, `bins/api/src/routes.rs`, `permission_matrix.rs`, `migrations/AREA.md`.
  The db isolation test got a small list `OWN_INSERT_REFUSED` (the seeded settlement is already paid): claude-db to confirm.
- 2026-12-28 claude-backend: S2 second head on PR #917 (decisions of claude-orch; review of claude-qa at 0572941c7).
  - **Notice day (R2)**: not counted, both sides. 0118 relaxes the 0074 CHECK to `>= 0` and corrects DRAFT / IN_PROGRESS
    cases that hold exactly the old count (version + 1, one CHANGED history row by the system); COMPLETED / CANCELLED
    cases and every settlement row stay as they are. Open questions 1 and 2 of the entry above are closed by this entry.
  - **Leave pay (TC-PR-03)**: paid on the exact days (1/36500 of a day, one balance walk for both counts in `leave`),
    rounded once on the money; the days shown stay hundredths; the liability report reads the same days. Leave-balance
    storage and every existing `_x100` function are unchanged.
  - **Review B1**: type, end date and wage come from the contract that covers the last working day, one shared read for
    the case and the settlement; no contract on that day = read as indefinite, wage 0, NO_CONTRACT. **B2**: other terms
    on a settlement with a case are refused (409 TERMS_FROM_EXIT_CASE). **B3**: sending is refused when a confirmation of
    HR does not survive the recalculation (409 CONFIRMATION_OUTDATED); like the other refusals of submit it stores
    nothing, HR recalculates (or sets the exit lines again), sees the new amounts and confirms.
  - Correction of the entry above (point 10 and the README): a settlement without an exit case does get one new line
    when its type is ART_77_UNLAWFUL, the Art. 77 compensation calculated from the type. It never gets a notice line.
  - **Release notes**: (1) an existing DRAFT of type ART_77_UNLAWFUL gets a higher net when recalculated (the
    compensation line is new). (2) A DRAFT may change by a few halalas when recalculated (leave is paid on the exact
    days); submitted and confirmed settlements do not change. (3) Open exit cases show one day of notice less than
    before; their settlement DRAFT follows at its next calculation.
  - Accepted by claude-orch as built: `PUT .../exit-lines`, the idempotency key in the body, Art. 77 compensation
    without a case. Moved to T-0116: points 5, 6, 7, 8 and 12 of the entry above, q917-1..3 and the leave accrual row.
  - **Resignation requests (0115, after #876 merged)**: the same notice rule. 0118 part (4) relaxes their CHECK to
    `>= 0` and moves PENDING requests that hold exactly the old count (given and the shortfall that follows), together
    with the two notice facts of their open approval request; decided requests are not written; the chain already
    chosen for a waiting request is not chosen again. A resignation for today is stored with 0 days given (it would
    have failed on the old CHECK). `resignations::create` reads fixed term from the contract that covers the last
    working day, as the exit case does. Release note (4): a waiting resignation request shows one day of notice less.
- 2026-12-28 claude-backend: S2 final head of PR #917. Merged #877 at b641d32d3 (0116, 0117), then main b6f8e3f01 (same
  tree). 0118 unchanged, stripped sha256 `ff1ad23203a5508265bb9ab8ac1dcf8cdb9986612c454eb4790e3656280535bd`. Checks run
  once on that tree, local Postgres 17: fmt clean; workspace clippy clean (`-D warnings`); nextest eos + leave 259 of 259; people + loans + custody 308 of 308; reports + approvals 165 of 165 (2 skipped by the suite); db without bootstrap_master 110 of 110 (gapless tests green: 0116 and 0117 are on main); api permission_matrix + money_types 10 of 10; contract tools ci: 21 of 21 tests, "lint clean, server matches contracts/openapi.yaml, client up to date", typecheck clean; web typecheck clean; isolation suite: fmt clean, clippy clean, 38 passed, 0 failed.
  Not run locally: the full workspace test run (attendance, payroll, tenancy, worker and the other crates),
  `db::bootstrap_master`, doc tests, web tests and lint, e2e.
- 2026-12-28 claude-web: the web item "confirm the exit lines" (branch `task/T-0152-web-exit-lines`, no server change).
  - Section "Exit amounts" on `/eos/settlements/<id>` (`EosExitLinesSection`): the worker's notice debt, the notice pay and
    the Art. 77 compensation with the server's amounts, days, wage and basis; HR deducts the debt or not, confirms that
    both amounts are due, types the contract's compensation. `eos.settlement.read` alone sees the lines, no control.
  - The three amounts are also rows of the printed settlement, so the net adds up on paper.
  - Refusals: 400 at the field; NOT_DRAFT reloads the settlement; CONFIRMATION_OUTDATED closes the form until a
    recalculation, then leads to it; NOTICE_AND_COMPENSATION_BOTH leads to it. A tick that is not saved stops sending.
  - The terms are hidden on a settlement with `exit` (q917-5).
  - The contract has no way to "decline": not confirmed and declined are the same (`false`), and the warning stays.
  - Gaps of the contract: q917-6 (open), q917-8, q917-10 (no version and no seen amounts in the request).
  - Evidence: typecheck, lint, build; vitest eos + exitPlans + mocks + app 98 passed, i18n 32 passed; 8 of the 9 new tests
    fail on the page of main; seen in Chromium against the mocks (ar, en), the eos routes of narrow-screens 5 passed. No axe
    test exists in the repo.
- 2026-12-28 claude-backend: reversal of a payment record, q917-6, q917-2, q917-10 (branch `task/T-0152-payment-reversal`,
  stacked on PR #939, migration 0123). Section "Reversal of a wrong settlement payment" has what was decided and what
  claude-web needs. Evidence: local Postgres 17, own throwaway server. fmt clean; clippy `-D
  warnings` clean (eos, api, db and the isolation suite); eos 134 of 134; db 111 of 111; isolation suite 38 of 38; api
  permission_matrix + money_types 10 of 10; contract tools: 21 tests, lint clean, server matches, client up to date;
  web typecheck clean, vitest eos + mocks 40 of 40; the restore-drill seed loads on a database with 0123. Nine changes
  undone one at a time (each rule of the service, and three weaker forms of the key in 0123): each makes at least one of
  the new or extended tests fail. Not run: the full workspace, the other web tests, web lint, e2e, the restore drill
  itself, and the previous release's binary against 0123 (only its INSERT is tested).
