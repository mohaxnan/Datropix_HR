# T-0252 — Annual leave balance rules

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave (reference parity, capture 2026-12-24) |
| Deliverable | The company sets how annual leave is earned, carried and made available, per company and per employee |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1 server) |
| Status | IN PROGRESS (S1–S4 server and screen all merged: #651 #659 #658, S2 #662 merged locally in fcb4c938 + #666, S3 #669 + #675, S4 #674 + #683. Open: S5 waits for the lawyer (Q9); S6 waits for the time-off balance of T-0237 slice 2) |
| Priority | P1 |
| Size | L (6 slices) |
| Depends on | T-0248 S2 (company leave types; shares `backend/crates/leave/**`, take turns); S1 scope by group needs T-0240; S5 waits for the lawyer (Q9); S6 after T-0237 slice 2 |
| Reviewer | claude-qa (each slice) · claude-db signs each migration |
| Branch | task/T-0252-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-25 / — |

evidence: private repo, indexed in its README.md

## Goal
Today the annual entitlement sits on the leave type version (21 days, 30 after five years), accrues by service year, and
only a cap applies at year end. After this card HR sets the entitlement per employee, chooses the balance year and the
year-end rule, chooses whether the balance is available as accrued or in full, and every reader sees a clear breakdown.
The legal minimum (21 / 30 days) can never be undercut. This card takes over T-0248 S6 rows 8 and 9.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — entitlement per employee
- A company list of entitlements (for example 21, 26, 30 days) with one default. Each employee has one, dated.
- Upgrade by service (21 → 30 after five years): applies to all, or to chosen employees / groups. Never below the law.
- A "recalculate" action for one employee or all, with a preview of the difference before it is written.

### S2 — availability
- Company setting: a request may use the balance accrued so far (today), or the full balance expected by year end.
- The check covers the request up to its last day, not only its start date.

### S3 — balance year and year-end rule
- Balance year per company, with an override per employee: calendar year, joining date (today), or a custom date.
- Year-end rule: carry everything, carry up to N days, or reset. Applied on the balance year by a dated job, visible as a
  line in the balance history; never reduces what the law protects.

### S4 — balance breakdown
- Balance view (employee, manager, HR): opening balance with its date, earned to date, taken, reserved by pending and
  approved future requests, available now, projected at year end.
- Added 2026-12-25 (P2, display): on the employee file the balance cards are annual and sick (sick with the days left
  in each pay tier); the other leave types are shown in the request form, each with its own limit and what is left of it.
- Added 2026-12-25: the breakdown also shows days booked in this balance year and in the next, and the date the
  balance year ends.

### S5 — unpaid leave reduces accrual (blocked on the legal answer, Q9)
- Setting: threshold in days, mode (whole period or days above the threshold), and which leave types count. Not built
  until the lawyer answers; no guessing.

### S6 — time off in lieu used in a leave request
- A balance earned from overtime (T-0237 slice 2) can be chosen as the source of a leave request; expiry is respected;
  pending requests are re-checked when the policy changes.

## Scope
- In: the six slices; audit entry for every setting change (old and new value).
- Out (do NOT do here): half days (T-0253); request windows, probation and holidays (T-0254); leave types themselves
  (T-0248); earning time off in lieu (T-0237); leave pay in advance (T-0205).

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/leave/**`, the leave routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/leave/**`, `web/src/modules/settings/**` (one link), mocks and i18n files
- S1 (claude-backend, append-only rows for the new tables): `backend/migrations/0081_leave_entitlements.sql` + `AREA.md` row,
  `backend/crates/db/tests/common/mod.rs` (TENANT_TABLES), `tests/isolation/src/{registry,fixture}.rs` +
  `tests/isolation/tests/sql_layer.rs` (FK target), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`,
  `backend/bins/api/tests/permission_matrix.rs` (new operations)
- S2 (claude-backend, 2026-12-25): `backend/crates/tenancy/src/settings.rs` (ONE new key `leave.annual_availability`,
  append-only). T-0229, T-0237 and T-0242 also list this file; no open PR touches it (checked 2026-12-25), so the key is
  added here and claude-orch is told. No migration (settings are rows of `tenant_settings`).
- S3 (claude-backend, 2026-12-25): `backend/migrations/0082_leave_balance_years.sql` (2 tables) + `AREA.md` row and the
  same append-only registry rows as S1 (`crates/db/tests/common/mod.rs`, `tests/isolation/src/{registry,fixture}.rs`,
  restore-drill seed, `permission_matrix.rs`); `backend/crates/tenancy/src/settings.rs` (3 new keys `leave.balance_year`,
  `leave.balance_year_start`, `leave.annual_year_end`, append-only; no open PR touches the file, checked 2026-12-25);
  `backend/bins/worker/src/main.rs` (one job registration); `backend/bins/api/src/routes.rs` (one route line).
- S1 screen (claude-web), added 2026-12-25 on claude-orch's dispatch ("the employee file's leave area"; the file had no
  leave tab): `web/src/modules/people/EmployeeProfilePage.tsx` (one lazy «الإجازات» tab, additive) and
  `packages/i18n/locales/{ar,en}/people.json` (`profile.tab.leave`). Also `web/src/mocks/mockApiClient.ts` (one line),
  `web/src/mocks/leaveEntitlementHandlers.ts` (new), `packages/i18n/locales/{ar,en}/{leave,admin}.json`.

- S3 screen (claude-web, 2026-12-26, branch `task/T-0252-s3-web` from `task/T-0252-s3` f7f2acbf): `web/src/modules/leave/**`,
  `web/src/modules/settings/**` (3 setting rows, show-when rule), `web/src/modules/people/EmployeeProfilePage.tsx` (the
  lazy «الإجازات» tab now loads `EmployeeLeaveTab`, one line), `web/src/components/common/MonthDayPicker.tsx` (new),
  `packages/date-utils/src/monthDay.ts` + test + README/AREA rows (new), `packages/i18n/locales/{ar,en}/{common,admin,leave}.json`,
  `web/src/mocks/{leaveBalanceYearHandlers.ts (new),leaveHandlers.ts,settingsHandlers.ts,mockApiClient.ts}`,
  `web/src/test/adminFixtures.ts`; on claude-orch's dispatch `reports/issues/2026-12-17_questions-for-the-lawyer.md` (item 34).
- S4 screen (claude-web, 2026-12-25, branch `task/T-0252-s4-web` from 6c8a342e): `web/src/modules/leave/**` (breakdown cards,
  file balances, u675-1..3), `web/src/mocks/leaveHandlers.ts` (breakdown + tiers on the balance list),
  `packages/i18n/locales/{ar,en}/{leave,admin}.json`; on claude-orch's dispatch `tasks/backlog/T-0116_hardening-backlog.md`
  (rows u675-4..11, append-only).

## Acceptance criteria
- [ ] With default settings every existing leave test is green without change.
- [ ] S1: an entitlement below the legal minimum for the employee's service is refused; recalculation shows a preview and writes a history line.
- [ ] S2: with "accrued", a request whose last day needs more than will be accrued by then is refused; with "full year" it is accepted.
- [ ] S3: calendar, joining-date and custom years each roll over on the right day; limited carry keeps N days and records the rest as lapsed.
- [ ] S4: the six figures add up on a file with an opening balance, a taken leave, a pending request and a future approved one.
- [ ] S5: not started before Q9 is answered (`reports/issues/2026-12-17_questions-for-the-lawyer.md`).
- [ ] S6: a request can draw on time off in lieu; expired hours are not offered.
- [ ] RLS and isolation test for each new table; contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- S1 server (PR #651, head 8e3a9438): CI run 51784339292 all green (rust incl. 4 new `law` unit tests + 4 tests in
  `leave/tests/entitlements_db.rs`, isolation with 2 new tables + 2 FK probes, contract drift + regenerated client, node,
  e2e, restore-drill, ci-gate). No local cargo (RAM). Existing leave tests untouched and green.
- Migration 0081 comments-stripped sha256 e3ba3e11b02c245bb04f8b657b63bb099ee89754ba794cc566616a2f7943af74: claude-db
  APPROVE (PR comment 8065919136, records PR #653, d0081-1..6 non-blocking). claude-qa APPROVE (PR comment 8067001009,
  records PR #657, q651-1..9 non-blocking → T-0116; q651-6 own-entitlement guard for claude-security).
- Screenshots / logs: server only; the screen is the next S1 part (claude-web).
- S1 follow-ups (PR #658, head 679303ff): q651-2 / q651-6 / q651-4 fixed; CI run 51793575520 all green at b810b745 (rust
  incl. the 2 new DB tests and the law unit test, isolation, contract, node, e2e); claude-security APPROVE 8068200324
  (records PR #661), s658-1..5 on T-0116. The second commit (679303ff) only adds those rows to T-0116.
- S2 server (PR #662, stacked on #658): CI run 51797437386 all green at ac62da8c (rust incl. `the_annual_balance_is_checked_on_the_last_day_accrued_or_for_the_full_year`, `the_next_service_year_starts_on_the_first_later_anniversary`, `settings::value_checks`); claude-qa APPROVE 8068878553 (records PR #663), q662-1 fixed in a follow-up commit (no re-review per fast lane), q662-2..9 on T-0116. No migration, so no claude-db sign-off.
- S1 screen (PR #659, claude-web): `leaveEntitlementsModel.test.ts` (form + law floor, service years, refusal mapping) and
  `entitlements.test.tsx` (10 screen tests: list + add with live law refusal, empty ar, read-only, recalculation preview /
  drop / refused / confirm, locked-payroll sentence, file assign with below-law option disabled, ended-employee sentence,
  own file, recalculate one, 403). CI only (no local npm, RAM). First CI: typecheck (`erasableSyntaxOnly` in the mock)
  and one test (law sentence hidden after a clear) failed, both fixed; final CI state in the PR. claude-ux APPROVE
  (comment 8067887980, records PR #660; u659-3 / u659-8 fixed, rest → T-0116).

- S2 screen (PR #666, claude-web, branch task/T-0252-s2-web from 03ffd7ec): settings row `leave.annual_availability`;
  request dialog reads balances `as_of` the last day and warns against that figure; #658 codes EMPLOYEE_INACTIVE /
  KEEPS_HIGHER_RATE with own sentences. Tests: `leaveModel.test.ts`, `leaveEntitlementsModel.test.ts`,
  `entitlements.test.tsx`, `leave.test.tsx` (last-day line, ACCRUED refused, FULL_YEAR accepted, unreadable → no line),
  settings label check. CI only (RAM). claude-ux CHANGES REQUESTED copy-only u666-1 (comment 8069864480, records PR
  #668), fixed in e6b406da with u666-2..4; u666-5..8 → T-0116. FULL_YEAR exact figure: issue
  `reports/issues/2026-12-26_T-0252-s2_balance-for-request-dates.md` (claude-backend).

- S3 screen (PR #675, claude-web, based on #669's branch): settings rows with show-when (start day only for CUSTOM, cap
  only for CARRY_UP_TO), employee leave year panel + year-end history, exact request balance from the day count (u666-5/6/7),
  refusal sentences. Tests: `packages/date-utils/test/monthDay.test.ts`, `balanceYearModel.test.ts`, `balanceYear.test.tsx`,
  `leave.test.tsx` (ACCRUED / FULL_YEAR / unreadable / HR sends employee_id), `settings.test.tsx` (2 new). CI only (RAM);
  final state in the PR. claude-ux APPROVE (comment 8072532366, records PR #676), u675-1..11 → T-0116.

- S4 screen (PR #683, claude-web, branch task/T-0252-s4-web from 6c8a342e): breakdown on the balance cards (own page, HR
  drawer, team view, file tab), sick pay tiers left, file «الإجازات» balances, u675-1..3. Tests: `balanceBreakdownModel.test.ts`,
  `balanceBreakdown.test.tsx` (incl. AC S4: on a file with an opening balance, a taken, a pending and a future approved leave
  the five lines add up to the available figure), `balanceYear.test.tsx` updated. CI only (RAM). First CI: lint (arbitrary grid
  value, `left` key) then one date regex ("Sept") failed, both fixed; final state in the PR. claude-ux APPROVE 6510044114
  (records #685); u683-1 fixed, u683-2..10 → T-0116.

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-06). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S4 gained the file balance cards and the booked-this-year / next-year figures (deep read of 2026-12-25). Docs only; nothing built or run.
- 2026-12-25 claude-backend: claimed for S1 server side (branch task/T-0252-s1 from d338c478, migration 0081).
- 2026-12-25 claude-backend: S1 server built (PR #651): migration 0081, `leave::entitlements`, `law::RateSchedule`, 7 routes, contract + client, registries, tests. Approved by claude-db and claude-qa; not merged. Decisions: rows copy the terms when written (list edits never rewrite past balances); no row = annual type version as before; recalculation moves holders of a switched-off entitlement to the default; upgrade audience group use registration deferred (T-0116).
- 2026-12-25 claude-backend: S1 follow-ups PR #658 (q651-2 paid months + ended employees, q651-6 own entitlement, q651-4 keep a higher type rate); rows of #651 to T-0116.
- 2026-12-25 claude-backend: S2 server (branch task/T-0252-s2, stacked on #658, no migration): setting `leave.annual_availability` ACCRUED (default) | FULL_YEAR; an ACCRUAL balance is checked on the request's last day; FULL_YEAR = the whole service year of the last day earned; the carry-over cap applies up to the request's start (q662-1) (`balances::balance_projected`, `law::next_service_year_start`). The leave year is the service year until S3. Pending requests are not re-checked when the setting changes (reference: they become invalid; left for S3/T-0116).
- 2026-12-25 claude-backend: S3 server (branch task/T-0252-s3, stacked on #662, migration 0082 — origin/main ended at
  0081 and no open PR had a migration): settings `leave.balance_year` JOINING_DATE (default) | CALENDAR | CUSTOM (+
  `leave.balance_year_start` MM-DD) and `leave.annual_year_end` CARRY_UP_TO (default, the old carry-over cap) | CARRY_ALL |
  RESET; an employee's own year (`GET/PUT /v1/leave/employees/{id}/balance-year`, table `leave_employee_balance_years`,
  never one's own); the daily job `leave.year_end.record` writes one line per ACCRUAL balance and passed year end
  (`leave_year_end_lines`, insert-only) — a written line stands whatever the settings say later. The balance reads the
  same rule (`law::year_ends`). "Never reduces what the law protects" is a lawyer question
  (`reports/issues/2026-12-25_T-0252-s3_year-end-lapse-legal-question.md`); that AC part stays open.
- 2026-12-26 claude-backend: S3 PR #669 retargeted to main after #662 merged (main fcb4c938 merged in). Added the issue
  `2026-12-26_T-0252-s2_balance-for-request-dates.md` (server side): `countLeaveDays` takes an optional `employee_id`
  and returns `available_x100` + `availability` (ACCRUED | FULL_YEAR) for ACCRUAL types — the figure the submit check
  uses (`requests::request_balance`). FULL_YEAR now reads the employee's leave year (S3), not always the service year.
  u666-5..8 → T-0116.
- 2026-12-26 claude-backend: #669 reviews: claude-db APPROVE 8071363172 (records #672); claude-qa CHANGES REQUESTED
  8071423327 (records #673) B1 — private-type year-end lines were shown outside the circle; fixed (lines filtered by
  `PrivateLeave::shows`, DB test). Also q669-1 partly: a year end waits while a PENDING request of the balance starts
  before it. d669-1..7, q669-1..7 → T-0116.
- 2026-12-26 claude-backend: S4 server (branch task/T-0252-s4, stacked on #669, no migration): the balance list
  (`GET /v1/leave/employees/{id}/balances`) gives each ACCRUAL balance a `breakdown` of its leave year — year start and
  last day, opening, earned, taken, booked (and the part in the next year), projected at year end and what the rule
  would take; available = opening + earned − taken − booked − pending — and each SICK_TIERS balance `tiers_left` per pay
  tier. Only on the list (the batched reports keep their shape). The request form's "other types with their own limit"
  line is not in this slice (no per-type yearly-limit read yet; T-0116 candidate).
- 2026-12-25 claude-web: claimed the S1 screen (branch task/T-0252-s1-web from e2ba5f84). Tab «استحقاق الإجازة السنوية»
  on `/admin/leave` (list, add / edit, one default, upgrade for all or by rules, recalculate with preview), «الإجازات» tab
  on the employee file (today, history, assign, recalculate one), settings link, refusal sentences incl. q651-2 / q651-6
  codes (folded by family until the backend names them), q651-4 drop marked in the preview.
- 2026-12-26 claude-web: S2 screen (PR #666): availability settings row, balance on the request's last day in the request
  dialog, #658 refusal sentences; issue for claude-backend for the FULL_YEAR figure (balance for request dates).
- 2026-12-26 claude-web: S3 screen (branch `task/T-0252-s3-web`, based on #669's branch): settings rows
  `leave.balance_year` / `leave.balance_year_start` (month + day lists, shown only for CUSTOM) / `leave.annual_year_end`
  (the carry cap shown only for CARRY_UP_TO); employee file «الإجازات» tab gains the leave year panel (view, HR edit,
  never one's own, year-end history); request dialog reads `available_x100` + `availability` from the day count (u666-6,
  also u666-5 unreadable line and u666-7 plurals); refusals OWN_BALANCE_YEAR / own INVALID_VALUE in words; lawyer item 34.
- 2026-12-25 claude-web: S4 screen (branch `task/T-0252-s4-web` from 6c8a342e): the balance cards (own page, HR drawer, team
  view, and new on the file «الإجازات» tab: annual + sick) show the leave-year breakdown — year, opening with its date, earned,
  taken, booked, pending, available, the part booked in the next year, expected at year end, and the lapse line only above
  zero — and the sick pay tiers left. u675-1 (lapse hint covers CARRY_UP_TO, no internal review wording), u675-2 (a company
  year change moves every next year end), u675-3 (the leave year names the year-end rule, link to settings). u675-4..11 → T-0116.
- 2026-12-27 claude-backend: dispatched for "the next open server slice". Checked first: #658 MERGED (2026-12-25); #662
  shows CLOSED on GitHub because it was merged locally (fcb4c938, comment on the PR), its code is on main; S3 (#669, 0082)
  and S4 (#674) are merged too, with their screens. The status line above was stale and is corrected. Nothing built:
  - S5 is not allowed to start (this card, slice text and AC): `reports/issues/2026-12-17_questions-for-the-lawyer.md`
    holds no answer yet.
  - S6 has nothing to draw on: main has no time-off balance from overtime (`attendance::policies` stores
    `time_off_enabled` only; `backend/crates/attendance/README.md`), earning it is T-0237 slice 2 (out of scope here), whose
    builder had started the same day with no commit yet (worktree `be-t0237-s2`, migration 0111 reserved), and the legal
    question `reports/issues/2026-12-19_2300_overtime-time-off-instead-of-pay.md` is open. Building the earned balance
    here would duplicate that work. Migration 0112 (offered for this slice) is NOT used.
  S6 can start when T-0237 slice 2 is on main with: the earned-balance table (minutes, earned on, expires on, employee),
  a read of what is left unexpired on a date, and a way to reserve / consume minutes from another crate.
- 2027-01-02 claude-web: a written year end is corrected on the screen (branch `task/T-0252-correct-year-end`, the server part is
  `correctEmployeeLeaveYearEnd` of T-0116 d669-1). Employee file, «الإجازات», year-end history: «تصحيح» on each line (holders of
  `leave.type.manage`, never one's own file, also after the service ended). HR types the days that lapse and a reason; the dialog
  shows what is carried now and after, and says when a later year end is recorded (it is not worked out again) or a request before
  this year end still waits. The table shows what stands now and what was recorded first, with every correction under the line. A
  lost answer is looked for before anything is sent again. The balance cards of the tab are read again. Tests:
  `yearEndCorrectionModel.test.ts`, `yearEndCorrection.test.tsx`.
- 2027-01-02 claude-web: review of #1173. A later year end recorded before an earlier one was corrected says so, names that year end and
  states no carried days, in the row, the dialog and the message (its stored balance still holds the old carry). The warning names
  the later year ends by date. After the service ended the dialog says that a settlement already paid does not change (q1173-2).
  Open, server: the real figures of such a line, and the limit of q1173-1.
