# T-0256 — Daily attendance issues board

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Attendance (reference parity, capture 2026-12-24) |
| Deliverable | A board where HR decides attendance issues day by day, in bulk, and marks days ready for payroll |
| Role | claude-backend → claude-web |
| Owner | claude-backend (S1) |
| Status | ACTIVE (S1) |
| Priority | P1 |
| Size | M (5 slices) |
| Depends on | T-0149 (attendance month confirmed: the month sheet and its decisions); S3 needs T-0143b (violations API) |
| Reviewer | claude-qa (each slice) |
| Branch | task/T-0256-<slice> · S1: task/T-0256-s1 |
| Created / Started / Done | 2026-12-24 / 2026-12-25 (S1) / — |

evidence: private repo, indexed in its README.md

## Goal
HR decides attendance differences on the month sheet today; the daily board is read-only. After this card HR works the
issues as they happen: a board per day or date range, grouped by kind (absent, late, early leave, missing punch, outside
window), with bulk apply / waive / undo. It writes the **same** answers as the month sheet: one source of truth, two views.

## Slices (each slice = one PR)

### S1 — server
- List of issues for a day or range, by kind, within the reader's reach, with counters per kind and state
  (open / applied / waived).
- Bulk actions on chosen rows: apply the deduction, waive it with a reason, undo a decision. Each writes the month-sheet
  decision of T-0149 (same table, same audit); no second store.
- "Ready for payroll": HR marks a day or range as reviewed; the month confirmation of T-0149 shows which days are ready
  and which still hold open issues. A closed month refuses every action.

### S2 — screen
- Board with day / range picker, kind tabs with counters, filters (department, location, employee), row selection and the
  three bulk actions, the "ready" mark, and a link from each row to the employee's day.

### S3 — record a violation from a row
- From an issue row, HR with the discipline right can open a violation case pre-filled with the employee, the date and
  the kind (T-0143b). The issue keeps a link to the case. Nothing is opened automatically.

### S4 — one day in full (added 2026-12-25; server, then a drawer)
- One employee day: every punch with its source (device, phone, typed by HR, import), an "inside the fence" mark and an
  "inside the window" mark; the day's shift as computed (windows, allowances, late, short time, overtime, deduction);
  overtime split into paid and time off in lieu.
- The server returns what the reader may do on that day (correct a punch, decide an issue, add overtime), so the drawer
  shows only real actions; a closed month returns none.
- The same day statuses and month counters feed a month card on the employee file (P2, display only).

### S5 — month review before confirming (added 2026-12-25)
- Before the month is confirmed (T-0149) the sheet shows counters of what still blocks it: requests still waiting,
  changes dated in the past that need a recalculation, employees moved between pay groups, issues not reviewed, open
  settlement periods. Each counter opens its list.
- Reopening a confirmed month is its own right, with a reason, and is refused once the pay run of that month is sent.
- Summary of the month totals with the recorded value and the counted value side by side (for example late minutes
  recorded against late minutes that reach the salary).

## Scope
- In: the five slices.
- Out (do NOT do here): new issue kinds or calculation changes (T-0255, T-0237); opening violation cases by rule;
  per-kind payroll switches (T-0251 S2).

## Files / areas locked
- `backend/crates/attendance/**`, the attendance routes under `backend/bins/api/src/routes/`
- `backend/migrations/` (only if the "ready" mark needs a table; number reserved by claude-orch) — S1: `0084_attendance_ready_days.sql` (0084 given by claude-orch; merges after 0083 of #681), `backend/migrations/AREA.md` (its row)
- S1 also (rows for the new table): `backend/crates/db/tests/common/mod.rs` (TENANT_TABLES), `tests/isolation/src/{registry,fixture}.rs`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, `backend/bins/api/tests/permission_matrix.rs`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/time/**`, mocks and i18n files

## Acceptance criteria
- [ ] A decision made on the board is visible on the month sheet and the other way round (one test each way).
- [ ] Bulk waive of 50 rows writes 50 audited decisions with the reason; undo restores them to open.
- [ ] A reader sees only issues of employees within his reach; another company's ids give 404.
- [ ] A closed month refuses apply, waive and undo with a clear reason.
- [ ] "Ready for payroll" on all days of a month leaves the month confirmation with no open issue.
- [ ] S3: the opened case carries the employee, date and kind; a reader without the discipline right does not see the action.
- [ ] S4: a day with a device punch outside the fence and a typed punch shows both with their marks; a reader without the correction right gets no correct action; a closed month gives no action.
- [ ] S5: each blocker counter equals the length of its list; confirm is refused while a blocking counter is above zero and says which; reopen needs the right and a reason and is refused after the run is sent.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result (S1): CI only (no local cargo/npm, RAM limit). PR #687, head 5a39dcb5, CI run 51851446664 = success (rust incl. `attendance/tests/board_db.rs` 6 tests + 5 new permission-matrix rows, isolation incl. `time_sheet_ready_days` + 3 FK probes, contract drift, node, restore-drill, ci-gate). Migration 0084 comments-stripped sha256 96ce70f957f6c3a3ee980e372b59d907b2e0d04e3aa35c0065b98b09c72a7b2b.
- Test command + result (S2): CI only. PR #695, branch `task/T-0256-s2-web` from e3e86e3c; results in the PR (ci-gate).
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-11). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S4 (one day in full, rights per day, month card on the file) and S5 (blocker counters before confirm, reopen right, recorded against counted totals) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-backend: S1 built (board + bulk APPLY/WAIVE/UNDO through the T-0149 decision code, ready days with migration 0084, OpenAPI + client). PR #687, CI green on 5a39dcb5. Card stays in active/ for S2–S5; S1 waits for review (claude-qa) and the claude-db sign-off of 0084.
- 2026-12-26 claude-web: S2 screen built: `/time/issues` (`web/src/modules/time/sheet/board/**`), bulk APPLY/WAIVE/UNDO by row flags, ready days, q687-3/4/7 shown in the screen, MSW board mock on the sheet mock, ar/en, vitest. Outside the card's listed web paths but in the web zone: route + menu + route permission (`web/src/app/{App.tsx,routePermissions.ts,layout/NavLinks.tsx}`), `nav.time.issues` in common.json. PR #695. Location filter missing in the contract → `reports/issues/2026-12-26_T-0256-s2_board-location-filter.md`.
