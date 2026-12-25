# T-0247 — Private leave types read as "Leave" on every read path

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features (hardening of T-0178 R8) |
| Deliverable | No reader outside the employee and the HR paper circle learns that a leave is Iddah, newborn care or dialysis, on any screen, report, export or task |
| Role | claude-backend (server, S1) → claude-web (labels, S2) |
| Owner | claude-backend (S1) · claude-web (S2) |
| Status | DONE — S1 PR #620 merged 969d5c95; S2 PR #640 merged 48634d95 |
| Priority | **P0 — MUST land before any real tenant and before any release that carries migration 0073** (PR #592) |
| Depends on | PR #592 (T-0178 S1, migration 0073: `leave_types.private`, `leave::codes::PRIVATE`, `requests::hide_private`) merged |
| Reviewer | claude-security (privacy / permission path, PROTOCOL §7 fast lane) · claude-qa for S2 |
| Branch | `task/T-0247-s1` (server; name given by claude-orch), `task/T-0247-s2-web` (web) |
| Rows closed | none directly (closes T-0178 R8 on the paths outside the leave crate; issue 2026-12-21_1800) |
| Created / Started / Done | 2026-12-22 / 2026-12-22 (S1) / 2026-12-25 (S2) |

## Goal
A leave of a private type (`leave_types.private = true`: `newborn_care`, `newborn_care_unpaid`, `iddah`, `iddah_short`,
`iddah_unpaid`, `dialysis`, and any company type marked private in T-0178 S2) shows as code `private` / «إجازة» / "Leave"
everywhere a reader outside its circle can see it. Payroll, the stored monthly sheet and the audit log keep the real
code. Health and family reasons are PDPL sensitive data (L Art 1(11), 1(13); `knowledge/pdpl-checklist.md` §7).

## Source
- Issue `reports/issues/2026-12-21_1800_private-leave-code-in-attendance-views.md` (claude-backend, on PR #592 branch
  `task/T-0178-s1`; lands on main with #592).
- claude-db sign-off of 0073 (`reports/reviews/2026-12-22_claude-db_signoff-0073-leave-statutory-types.md`, section
  "Private leave codes"): the exposure becomes real when #592 merges.
- Paths below found by `git grep leave_type_code|leave_types` and an OpenAPI response walk on
  `origin/task/T-0178-s1` @ `c28707b2` (2026-12-22, claude-security). Re-grep after rebasing: new readers may exist.

## The rule (one rule, one helper)
**Who sees the real type:** the employee herself (the caller's membership is her employee), or a caller who holds
`leave.paper.open` with that employee in scope (`holds_on(tx, caller, PAPER_OPEN, employee)`). Everyone else sees
code `private`, `leave_type_id` = nil uuid, `event_date` = null, name «إجازة» / "Leave".

Why `leave.paper.open` and no new right: it is the HR circle that already opens the medical / death paper of the same
leave (T-0208, catalog `access/src/catalog.rs`: scoped, sensitive, needs `leave.request.read`), and #592's
`requests::hide_private` already uses it. A manager holds `leave.request.read` but not `leave.paper.open`, so he sees
dates and days, not the reason. No migration, no catalog row.
**Note for claude-orch:** T-0178 R8 text says "holders of `leave.request.read` with HR scope"; the code in #592 uses
`leave.paper.open`. This card takes the code's rule; please align the R8 wording in T-0178 (not in this card's locks).

**Which codes are private:** a code is private when ANY version of it has `private = true` (read from `leave_types`,
never a hard-coded list; company private types of S2 are covered without a change). Safer than the version in force,
and d0073-4 asks the api to refuse flipping `private` between versions anyway.

**Where the rule lives:**
- `leave::privacy` (new module): `PrivateLeave::load(tx, caller)` reads the private codes once and answers
  `shown(employee_id, code) -> &str` with a per-employee cache (as `hide_private` does). `requests::hide_private`,
  `absences`, `balances`, `cancel` preview call it. `reports` and `today` (which depend on `leave`) call it directly.
- `attendance` must not depend on `leave` (it is the other way round: `leave::calendar::LeaveCalendar` implements
  `attendance::AbsenceCalendar`). Add the reader's view to that port (e.g. a method returning a
  `Box<dyn LeaveMask>` for the caller) and mask in the attendance read / export functions. The port's existing
  `LeaveSpan` / `PendingLeave` stay real: payroll (`unpaid_type_codes`, `lost_share_on`) reads them.
- Mask at the read edge, after the scope filter, before serialising or rendering (JSON, xlsx, pdf). Never mask in
  what is stored or in what payroll reads.

## Read paths to cover (every one gets a test, see Acceptance)

### A. Already masked by #592 (keep; regression test only)
| # | Path | Code |
|---|------|------|
| A1 | `GET /v1/leave/requests`, `GET /v1/leave/requests/{id}` (also the team calendar page) | `leave/src/requests.rs` `hide_private` |
| A2 | Approval request facts → approvals inbox, request detail, `GET /v1/approvals/all-requests/xlsx`, printed request (`reports/src/request_print.rs`, `request_words.rs`), request names (`approvals/src/request_names.rs`), condition facts | facts written as `private` at submit (`requests.rs` `shown_code`) |
| A3 | Task record facts (`bins/api/src/routes/tasks.rs` `TaskRecordType::LeaveRequest`) | goes through `leave::requests::get` |
| A4 | `GET /v1/today/absences` board | `leave/src/absences.rs` (masked for everyone: colleagues' board; keep) |

### B. Not masked today — must be fixed here (server, S1)
| # | Path (endpoint) | Code |
|---|-----------------|------|
| B1 | `GET /v1/time/roster` | `attendance/src/roster.rs` (`leave_type_code` from the calendar) |
| B2 | `GET /v1/time/roster/export` (file) | same rows, export writer in `attendance` / `bins/api/src/routes/time.rs` |
| B3 | `GET /v1/time/sheets/{le}/{month}/items` (`SheetItem.leave` = `SheetPendingLeave`, `SheetDayValue`) | `attendance/src/sheet/read.rs`, `sheet/days.rs`, `sheet/value.rs`, `sheet/mod.rs`, `sheet/shapes.rs` |
| B4 | `GET /v1/time/sheets/{le}/{month}/pdf` and `/xlsx` | sheet render from `time_sheet_days.leave_type_code` (`sheet/closed_shapes.rs`, `sheet/reconcile.rs`) |
| B5 | `GET /v1/time/sheets/{le}/{month}/history` and team-review / opinions answers that carry day values (verify each) | `attendance/src/sheet/**` |
| B6 | `GET /v1/time/sheet-differences`, `/{id}`, `POST …/decide`, `POST …/move` (`SheetDayValue` before / after) | `attendance/src/sheet/**` differences |
| B7 | `GET /v1/time/employees/{employee_id}/attendance` (`AttendanceDay.leave_type_code`) | `attendance/src/report.rs` |
| B8 | `GET /v1/reports/attendance` and `/xlsx` (verify whether a code or name is written; mask if so) | `reports/src/attendance.rs`, `attendance/src/report.rs` |
| B9 | `GET /v1/reports/leave` and `/xlsx`: `LeaveRow` per employee per type, and `LeaveTypeTotal` per type | `reports/src/leave.rs`, `leave/src/reporting.rs` |
| B10 | `GET /v1/leave/employees/{employee_id}/balances` (`LeaveBalance` rows of private types: used / pending days reveal the leave) | `leave/src/balances.rs` |
| B11 | `GET` / `POST /v1/leave/requests/{id}/cancellation` (`LeaveCancellationPreview.leave_type_code`; a holder of `leave.request.cancel_approved` need not hold `leave.paper.open`) | `leave/src/cancel.rs` |
| B12 | `GET /v1/people/employees/{employee_id}/overview` (`OverviewLeaveItem`) — today masked for everyone, even the employee and HR: switch to the helper so the circle sees the real type | `today/src/person.rs` (via `absences::overlapping`) |
| B13 | The response of `POST /v1/leave/employees/{id}/balance-adjustments` and `POST /v1/leave/requests` | these callers already hold HR rights or are the employee; verify with the helper, no special case |

Rules for B9 / B10 (rows, not only codes):
- B10: a reader outside the circle gets NO balance row of a private type (a row named "Leave" with used days is still a
  disclosure, and its presence alone says "this person has such a type").
- B9 rows: per-employee rows of a private type are left out for readers outside the circle of that employee.
  B9 totals: all private types fold into one total `private` / «إجازة» unless the caller holds `leave.paper.open`
  company-wide (an `employee_count` of 1 for `iddah` in a small department names the person).

### C. Self-service — the employee herself; must keep the REAL type (test that nothing is masked)
`GET /v1/me/schedule`, `GET /v1/me/summary`, `GET /v1/me/attendance-months/{month}`, `GET /v1/leave/me`
(`bins/api/src/routes/me.rs`, `selfservice/src/lib.rs`).

### D. Keep the real code (decided; no change, documented)
| # | Path | Why |
|---|------|-----|
| D1 | `time_sheet_days.leave_type_code` (stored, `sheet/confirm.rs`) | payroll pays unpaid private days from it |
| D2 | Payroll reads: `payroll/src/attendance_month.rs`, `attendance_difference.rs`, `leave/src/payroll.rs`, `GET /v1/payroll/runs/{run_id}/attendance` (no code in its answer; verify) | pay correctness; no code leaves the server |
| D3 | Audit log `after` JSON (`requests.rs` submit, `cancel.rs`, `balances.rs` adjust) read by `GET /v1/audit/events` | legal evidence; `platform.audit.read` is company-wide and sensitive. Residual (role with audit read but not `leave.paper.open`) → T-0116 |
| D4 | `bins/api/ops/builtin_request_facts.sql` | operator check; prints fact names, never values |
| D5 | Notifications | `LEAVE_CANCELLED` carries only the start date (`cancel.rs` `tell`); no leave notice carries a type. Guard test below |
| D6 | `GET /v1/leave/types`, `GET /v1/leave/day-count` | the type catalogue and the caller's own input, not a person's leave |

## Scope
- In (S1 server): `leave::privacy` helper; port extension for `attendance`; masking on B1–B13; contract descriptions
  of the affected fields say "`private` when the reader may not see the type (T-0178 R8)"; tests below; leave and
  attendance AREA/README notes.
- In (S2 web): one label function (e.g. `leaveTypeLabel(code, types)` in `web/src/modules/leave/leaveModel.ts`)
  mapping `private` → «إجازة» / "Leave", used by every leave label: `leaveUi.tsx`, `MyLeavePage.tsx`,
  `TeamCalendarPage.tsx`, `LeaveApprovalDetails.tsx`, `CancelLeaveDialog.tsx`, `AdjustBalanceDialog.tsx`,
  `approvals/requestFacts.ts`, `tasks/admin/conditionSources.ts`, `reports/LeaveReportPage.tsx`,
  `reports/AttendanceReportPage.tsx`, `time/AttendanceCalendarPage.tsx`, the roster and sheet pages under
  `web/src/modules/time/**`, `today/TodayCards.tsx`, `people/file/FirstPage.tsx`, `me/MyHomePage.tsx`; mocks in
  `web/src/mocks/*Handlers.ts` get one masked row each. No raw `private`, no "unknown type", no colour or icon per
  private type; a type filter never offers a private type to a reader outside the circle.
- Out: a new permission; masking in payroll or in stored rows; T-0178 S2 audience; changing the today board rule (A4).

## Files / areas locked
- S1: `backend/crates/leave/src/{privacy.rs (new),lib.rs,requests.rs,absences.rs,balances.rs,cancel.rs,calendar.rs,reporting.rs}`,
  `backend/crates/leave/README.md`, `backend/crates/leave/tests/**`
- S1: `backend/crates/attendance/src/{lib.rs,roster.rs,report.rs}`, `backend/crates/attendance/src/sheet/**`,
  `backend/crates/attendance/tests/**`, attendance AREA/README
- S1: `backend/crates/reports/src/{leave.rs,attendance.rs}`, `backend/crates/reports/tests/**`
- S1: `backend/crates/today/src/person.rs`, `backend/crates/today/tests/**`
- S1: `backend/bins/api/src/routes/{time.rs,reports.rs,leave.rs,people.rs}` (only if the mask is wired there),
  `backend/bins/api/tests/**`
- S1: `contracts/openapi.yaml` + `packages/api-client/src/schema.d.ts` (field descriptions only; hot spot — take it only
  when no other card holds it)
- S2: `web/src/modules/{leave,approvals,tasks/admin,reports,time,today,people/file,me}/**` (the files above),
  `web/src/mocks/**`, `web/src/i18n/**`
- No migration.
- S1, added by claude-backend at claim (claude-orch's brief, 2026-12-22): `tests/isolation/src/registry.rs` (the flaky
  `time_policies_position_unique` seed; fixture only, no migration), `backend/crates/attendance/README.md`.

## Acceptance criteria (invented data only; tenant A and B both seeded)
Server (S1) — DB / API tests, each with an `iddah` (or `dialysis`) leave of employee E and three readers: E herself,
HR with `leave.paper.open` on E, and E's manager with `leave.request.read` + the time / report rights but NOT
`leave.paper.open`:
- [ ] Helper unit tests: own employee → real; `leave.paper.open` on E → real; manager → `private`; `leave.paper.open`
  with a TEAM reach that does not cover E → `private`; a code private in an OLD version only → `private`; a company
  private type → `private`; a non-private type → real for everyone.
- [ ] B1 roster, B2 roster export, B3 sheet items, B4 sheet pdf + xlsx, B5 history / team review, B6 sheet differences,
  B7 employee attendance, B8 attendance report + xlsx: the manager sees `private` / «إجازة» (export: search the
  generated xlsx cells and the pdf text for `iddah`, `عدة`, `dialysis`, `غسيل` → none); HR with `leave.paper.open`
  sees the real code.
- [ ] B9 leave report + xlsx: the manager gets no per-employee private row for E and one folded `private` total; HR
  with company-wide `leave.paper.open` gets the real rows and totals.
- [ ] B10 balances: the manager gets no row for any private type; E and HR get them.
- [ ] B11 cancellation preview: a holder of `leave.request.cancel_approved` without `leave.paper.open` gets `private`.
- [ ] B12 overview: E and HR see the real type; the manager sees `private`.
- [ ] A1–A4 regression: still masked for the manager (all-requests xlsx cell is «إجازة»).
- [ ] C self-service: E sees the real code on every C endpoint.
- [ ] D1/D2: after confirming the sheet, `time_sheet_days.leave_type_code` = `iddah_unpaid` (real) and the payroll run
  still counts those days as unpaid (existing payroll test extended with a private unpaid type).
- [ ] D5 guard: a test lists every `NotificationKind` that `leave` emits and asserts its params carry no type code.
- [ ] Isolation: tenant B's `leave.paper.open` holder never makes tenant A's leave visible (helper runs inside the
  tenant tx; probe with a real B membership id).
- [ ] No N+1 per day: the helper loads private codes once per request and checks `leave.paper.open` once per employee.
- [ ] Contract descriptions updated; `schema.d.ts` regenerated; ci-gate green.
Web (S2):
- [ ] Vitest: every listed screen renders «إجازة» (ar) / "Leave" (en) for code `private`, RTL and LTR; no raw
  `private`; no type filter option for a private type to the manager.
- [ ] Found on the screen (QUALITY A.9): the manager opens roster, monthly sheet and leave report of a person on Iddah
  and sees «إجازة» with dates; HR sees «إجازة عدة».

## Evidence (filled by owner before moving to review/)
- Test command + result: local `cargo clippy -p attendance -p leave -p reports -p today --tests -- -D warnings` clean;
  `cargo test -p leave --lib privacy` 3 passed; `cargo test -p attendance --lib sheet::value` 8 passed; contract check
  against a server dump OK. DB/API tests in CI (PR #620): on 1fc4349d contract, isolation (flake fix), node, e2e, guards
  pass; rust failed in `private_mask_db::balances_and_cancellation_follow_the_circle` (test world had no payroll port ->
  `cancel::preview` Internal by design); fixed in the test at c785f7fe. CI on c785f7fe: everything pass except `rust` and
  `node` still PENDING when work was paused (2026-12-22).
- Grep after rebase (new readers of `leave_type_code` since `c28707b2`): none (only the test and the AREA doc); origin/main
  still 3888e347, no merge needed.

### Evidence S2 (web, claude-web, 2026-12-25)
- One rule: `leaveTypeLabel(code, types, pick, privateWord)` in `web/src/modules/leave/leaveModel.ts` (`private` →
  «إجازة» / "Leave" even before / without the type list; known code → name; unknown → code), `PRIVATE_LEAVE_CODE` in
  `leaveTypes.ts`. `useLeaveTypes().name` (leaveUi) calls it, so every screen that names a type through it follows:
  `leaveUi` BalanceCards, `MyLeavePage`, `TeamCalendarPage`, `LeaveApprovalDetails` (+ inbox `LeaveFactsLine`, which
  now masks without the provider too), `CancelLeaveDialog`, `LeaveBalancesPage`, `time/AttendanceCalendarPage`,
  `today/TodayCards`, `people/file/FirstPage`, `me/MyHomePage`. `reports/LeaveReportPage` maps `private` itself
  (server names). Task rule conditions (`tasks/admin/conditionSources.ts`): `leaveTypeChoices` folds the private
  types into one choice `private` (the facts carry `private`, so `iddah` would never match).
- No change needed (checked): `approvals/requestFacts.ts` (`leave_type_code` is ELSEWHERE, shown by
  LeaveApprovalDetails), roster and sheet pages (they show "on leave", never a type), `AttendanceReportPage` (days only),
  `AdjustBalanceDialog` (HR action; offers ACCRUAL types of the catalogue). `web/src/modules/approvals/**` not touched.
- Mocks: one masked row each — `todayHandlers` (rest of week), `timeHandlers` (every other leave day), `sheetHandlers`
  (pending leave), `scheduleHandlers` (optional leave map), `reportsHandlers` (folded `private` total),
  `employeeOverviewMock` (next leave), `leaveHandlers.maskLeave()` helper for tests.
- Tests (vitest, CI only — RAM rule, no local run): `leaveModel.test.ts` (label + choices), `leave.test.tsx` (team
  calendar ar/rtl + en/ltr, inbox line + request details, the employee keeps the real type), `cancelLeave.test.tsx`
  (preview ar + en), `today.test.tsx` (board ar + en), `reports.test.tsx` (folded total ar + en),
  `firstPage.test.tsx` (next leave ar + en); each asserts no `private` text. CI: see PR.
- Not done here: the QUALITY A.9 "found on the screen" walk (needs a running server with a private leave) → claude-qa.

## Log
- 2026-12-22 claude-security: card written for claude-orch from issue 2026-12-21_1800 and the claude-db 0073 sign-off;
  paths from a grep + OpenAPI walk of `origin/task/T-0178-s1` @ `c28707b2`.
- 2026-12-22 claude-backend: S1 built on `task/T-0247-s1`, PR #620 (not merged). PAUSED by Owner at head c785f7fe with
  CI `rust` + `node` pending. Next: read CI on c785f7fe; if green -> move card to review/ (Status REVIEW) for claude-security;
  if red -> fix, push, repeat. Re-check origin/main for new `leave_type_code` readers before review.
- 2026-12-23 claude-security: one-round review of PR #620 @ d1a45036: APPROVE (comment 8006963486), merged 969d5c95.
  Every B path checked in code (B5/B8 carry no code; B4 renders no type); s592-3 closed by B11. Backlog s620-1..3 in
  T-0116. Review: `reports/reviews/2026-12-23_0900_claude-security_PR620_T-0247-s1.md`. S2 (web, claude-web) still to do
  — card stays the S2 reference; claude-orch re-opens or splits it for S2.
- 2026-12-25 claude-web: S2 built on `task/T-0247-s2-web` from origin/main 5e3e038f (took over the uncommitted
  2026-12-23 start in `C:/dev/wt-T-0247-s2-web`, ported onto current main). Card done/ -> review/ for claude-qa (one
  round). Evidence S2 above.
- 2026-12-25 claude-web (for claude-orch): S2 merged #640 48634d95 (claude-qa APPROVE 6506459882, no blocking; q640-1..6 in
  T-0116). Card review/ -> done/.
