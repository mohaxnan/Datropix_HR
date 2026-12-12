# T-0140 — UAT live-run findings L5–L15, backend side (+ roles screens M1/w145-4, violations review)

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · UAT fixes |
| Deliverable | Fixes for `ai-workspace/uat/06_live-run-findings.md` (PR #361) L5–L15, backend side |
| Role | claude-backend (web side: T-0141, claude-web, parallel) |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P0 (UAT blockers / high) |
| Depends on | T-0145 part A (PR #369, merged into main), T-0142 (PR #373, on main) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7) |
| Branch | task/T-0140-uat-live-findings-backend (from #369 head 8a0f57e9, main merged in) |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

## Goal
The approver sees whose request it is, the menu knows the caller's permissions, a manager sees his own
team by name, the Today board and the bell agree, no read answers 409, the demo has this month's
punches and in-force contracts, Arabic letters follow the employee's gender, payslips print names, the
leave balance explains what is not counted, the EOS report shows a missing wage as missing, the roles
screens show people instead of ids, and a disciplinary refund or a changed objection never silently
disappears or deducts the wrong amount.

## Scope
- In: findings L5, L6, L7, L8, L9, L10, L11, L12, L13, L14, L15; roles screens M1 + w145-4; violations
  review item (refund without contract) + orch additions (a) lock-time check, (b) final settlement.
- Out: web screens (T-0141); (b) final settlement refund/notes → **T-0142b** (see D11); any legal rule or rate.

## Files / areas locked
- contracts/openapi.yaml, packages/api-client/src/** (generated)
- backend/crates/{kernel,approvals,access,audit,identity,people,alerts,today,jobs,leave,letters,payroll,discipline,reports}/**
- backend/crates/attendance/src/demo.rs ONLY (T-0144 rebuilds attendance; one line touched)
- backend/bins/api/src/** (auth, roles, audit, people routes), backend/bins/api/tests/permission_matrix.rs
- backend/migrations/0033_payroll_run_reopen_after_approval.sql + AREA row (number given by orch; 0032 = T-0144)

## Decisions (defaults taken without asking — Owner: speed)
- D1 (L5) One shared shape for a person on a screen: `EmployeeRef` {id, employee_code, full_name_ar,
  full_name_en} moved from `people::insights` to `kernel::people` (schema unchanged, people re-exports
  it). approvals is layer 2 and may not call people → new port method `OrgDirectory::names` (default:
  nobody has a name; `PeopleDirectory` implements it). Names are filled ONLY in functions that already
  decided the caller may see the request/delegation: inbox, mine, detail (+history), history by actor,
  submit/decide/cancel/resubmit responses, delegation list/create/revoke. Nothing else of the employee.
- D2 (L6 / item 2) `SessionView.permissions` = codes of `access::effective::effective_permissions` for
  the own membership (the PR #369 source — no second rule), sorted; filled by the api on GET session,
  callback and switch.
- D3 (L7) One small scoped endpoint `GET /v1/people/team` (`listMyTeam`): the caller's reporting line
  = the TEAM rule of `people::insights::scope_of` (manager chain, 10 levels), ACTIVE only, names + code.
  Check: `selfservice.summary.read` (every default role) so a member without a usable role is refused
  like `/v1/me/*`. The attendance/leave endpoints were NOT changed (T-0144 rebuilds attendance).
- D4 (L8) **One source = the bell** (`notifications`). `TodaySummary.unread_alerts` now equals
  `GET /v1/me/notifications/unread-count` (new `alerts::inbox::unread_of`). `/v1/today/alerts` stays
  (board rows) but no longer drives the counter; T-0141 should show the bell's items on the Today card.
- D5 (L9) Root cause: the Today board registers the daily schedule on first use
  (`generate::ensure_schedule`); parallel first reads both found no schedule and both INSERTed it →
  23505 → `JobsError::Conflict` → 409 on a GET. Fix in `jobs::upsert_schedule`: transaction-scoped
  advisory lock per (tenant, schedule name) before reading the row; the second caller waits, then
  sees the committed row and updates. Fixes every lazy schedule registration, not only Today.
- D6 (L10) `attendance::demo` seeds from the 1st of the previous month up to YESTERDAY (one line).
- D7 (L11) Arabic letters: new template token `{{gender:masculine|feminine}}` (validated: exactly one
  `|`; one side may be empty); every Arabic default template uses it (يعمل/تعمل, لا يزال/تزال,
  يتقاضى/تتقاضى, عمل/عملت, كان/كانت, عمله/عملها, طلبه/طلبها, منحه/منحها, يعود…/تعود…,
  راتبه…حسابه/راتبها…حسابها); the Arabic nationality adjective takes ة for a woman (سعودية).
  Templates already stored in a company keep their text (seeded once): the demo is rebuilt from an
  empty DB; a live company edits its template (no tenant is live).
- D8 (L13) Payslip PDF: a company component prints its own Arabic/English name (latest version of the
  employee's `payroll_pay_components` row for that code); the month prints as `نوفمبر 2026` / `November 2026`.
- D9 (L14) `CUSTODY_UNACKNOWLEDGED.pending_days` = real days since the handover when the notification
  is written (bound raised to 36 600; APPROVAL_PENDING_LONG unchanged).
- D10 (L12) Hypothesis confirmed = carry-over cap. `LeaveBalance.not_counted` = {days_x100 (= forfeited),
  reason CARRY_OVER_CAP, carry_over_max_days}. Unit test reproduces the UAT numbers exactly: 8 years of
  service ending on the as-of day → accrued 195.13, +10 opening, cap 30 at the anniversary, 2 days in
  the new service year → 175.13 not counted, 28 available. EOS encashment (settlement AND liability
  report) reads `leave::payroll::annual_available_x100` = the same `available` → same rule, no change.
- D11 (L15) Seed gap, not a calculation bug: EMP-0004 is non-Saudi → 24-month FIXED contract from the
  hire 31 months ago → ended 7 months ago → no contract on the date → wage 0. Fixes: (1) demo fixed
  terms are whole 2-year terms that still cover today; (2) the report shows a missing wage as missing:
  `wage_base/award/leave_encashment/total` nullable when NO_CONTRACT, left out of the totals,
  `missing_wage_count` added; Excel prints «غير متوفر». No legal rule changed (an expired fixed-term
  contract is NOT assumed renewed — reported for the legal backlog, see below).
- D12 (item 11) **Carry visibly.** A DISCIPLINARY_REFUND held for an employee without a contract in the
  run is now released (stays owed) and shown on the payslip as carried with the new reason `NO_CONTRACT`;
  the next run that covers him pays it. Before: the lock confirmed it as refunded although nothing was paid.
- D13 (orch addition a) At lock, `discipline::payroll::changed_since_calculation` finds employees whose
  held penalty now has an OPEN objection, or whose objection decision takes less than held, or whose
  objection was ACCEPTED/AMENDED after `calculated_at` (employees paid by the run). Then: 409
  `PENALTIES_CHANGED` (field `run`) + one `employee:<code>`/`OBJECTION_CHANGED` per employee, and the
  run goes back to CALCULATED (committed, audited `payroll.run.reopen`) — an APPROVED run cannot be
  recalculated otherwise. The lock itself stays a manual click. **Migration 0033 was unavoidable**: the
  0020 state-machine trigger had no APPROVED → CALCULATED transition (CI: the reopen returned Internal);
  without it a refused run would be stuck at APPROVED forever. 0033 replaces the trigger function with
  exactly that one extra transition. Needs claude-db sign-off. The db gapless-number test stays red
  until 0032 (T-0144) merges — same situation as 0030/0031 before.
- D14 (orch addition b) Final settlement refund exactly once + open-objection note → **T-0142b**: it needs
  a hold column on `discipline_objections` (settlement id, like `refund_run_id`) = a migration, plus a
  settlement field; beyond a small change. Card created in backlog.
- D15 (item 10) Roles: `Member.employee`, `PermissionHolder.employee` (who-can list + CSV rows),
  `RoleView.created_at/created_by_membership_id/created_by` (list/get/create/update), audit
  `actor_employee` + `subject_employee` (membership_role events) — the audit names only for callers
  who also hold `platform.role.read` company-wide.

## Attendance touched (T-0144 is rebuilding it)
- `backend/crates/attendance/src/demo.rs`: `to = today.pred_opt()` (+ module doc line). Nothing else.

## Reported, not changed (legal / rates)
- An employee still working after a FIXED-term contract ended has no contract in our data → payroll
  NO_CONTRACT and EOS NO_CONTRACT. Saudi Labour Law treats a continued fixed-term contract as renewed
  (Art. 55); whether we should model that is a legal question for claude-research, not changed here.

## Acceptance criteria
- [x] Contract first (pushed before the code, commit 1c4a035f), client regenerated, lint clean
- [x] DB tests for 1, 3, 5 (+ 11a): see Evidence
- [x] No legal rule or rate changed; one unavoidable migration (0033, D13)
- [ ] CI ci-gate green (contract drift check runs the server document in CI)

## Evidence (filled by owner before moving to review/)
Machine: 1 GB free RAM, no Docker → DB tests compiled here, run in CI (ci-gate).
- Contract: `lintContract(openapi.yaml)` → 0 problems; `npm --prefix contracts/tools run generate` → client
  regenerated (committed). The drift check (server document) runs in CI.
- Local: `cargo check -p people --features openapi` (kernel, access, audit, approvals, alerts, people) → OK;
  `cargo check --tests -p kernel -p jobs -p approvals -p people -p leave -p letters -p today -p reports
  -p payroll -p discipline -p identity -p attendance` → see below; `cargo fmt --all` applied.
- New / changed tests (item → test):
  - 1 (L5): `leave/tests/leave_db.rs::approval_views_name_the_people_only_for_those_who_may_see_the_request`
  - 3 (L7): `leave/tests/leave_db.rs::a_manager_lists_only_his_own_team` (another manager's team and another
    company invisible); api matrix row `/v1/people/team` (every default role) in `permission_matrix.rs`
  - 4 (L8): `today/tests/today_db.rs::the_daily_run_writes_alerts_once_and_each_user_reads_his_own` (board = bell)
  - 5 (L9): `jobs/tests/queue.rs::two_first_upserts_at_the_same_time_both_succeed`
  - 7 (L11): `letters render::tests::arabic_letters_follow_the_gender`; (L13)
    `payroll payslip_pdf::tests::components_print_their_names_and_the_month_its_name`; (L14)
    `today notify::tests::custody_days_are_the_real_days_since_the_handover`
  - 8 (L12): `leave law::tests::the_uat_balance_is_the_carry_over_cap`; `leave_db` annual test asserts `not_counted`
  - 9 (L15): `people demo::fixed_term_tests::a_demo_fixed_term_still_covers_today`; `reports_db` EOS rows
  - 11a: `discipline/tests/employee_side_db.rs::a_lock_after_an_objection_changed_is_refused_until_recalculated`
- NOT verified locally: running any DB test; the api crate build (≈30 min here) — CI.

## Log
- 2026-12-13 claude-backend: claimed (orch brief), branch from #369 head; contract pushed first.
- 2026-12-13 claude-backend: CI round 1 — contract green; rust red only on the new lock test (Internal:
  the 0020 trigger forbids APPROVED → CALCULATED) → migration 0033. Web half committed on this branch
  by the T-0141 session (orch decision).
