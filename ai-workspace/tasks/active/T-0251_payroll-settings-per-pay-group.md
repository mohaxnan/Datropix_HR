# T-0251 — Payroll settings the company chooses, per pay group

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | A payroll settings page: day basis, proration, wage basis per rule, which attendance deductions reach the salary, retroactive lines |
| Role | claude-research (law check, S1) → claude-backend → claude-web |
| Owner | claude-backend (S1 server, with the claude-db part) |
| Status | ACTIVE: S1 server in PR #868 (branch task/T-0251-s1-server, migration 0114); only the built-in values are offered until the law check |
| Priority | P1 (S4 is P2) |
| Size | L (5 slices) |
| Depends on | T-0250 S1 (pay groups), T-0229 (legal floors in payroll), T-0203 (corrections after the month); S1 waits for the law check of the day basis |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off (payroll change, PROTOCOL §7) |
| Branch | task/T-0251-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-27 / — |

evidence: private repo, indexed in its README.md

> 2026-12-29 (claude-orch): the pages of this card follow the design approved for **T-0280**. S5: target is B (an editor); ADR in T-0280 S0.
> q950-2: a run that was not sent takes the settings in force at its next calculation; from sending on it keeps them. This replaces "applies from
> the next unopened month" in S1 and S5. The triggers of 0114 change in S2.
> **ADR-0018 (2026-12-29) replaces these parts:** S1 "working days of the month" is not offered; S2 a missing punch has no amount of its own;
> S5 has no conditions, no minimum / maximum blocks and no other items' results as inputs.
> q950-2a: a run that was ever locked keeps its settings, also after a reopen (details in T-0280).

## Goal
Calculation choices that are fixed in code today become company settings with a company default and an optional value per
pay group. The legal floors of T-0229 stay enforced whatever the company chooses; a setting below the law is refused with
the law value shown.

## Slices (each slice = one PR; server first, then screen)

### S1 — day basis and proration
- Setting "day basis": 30 days always (today's behaviour, default) / calendar days of the month / working days of the month.
- Setting "proration for joiners, leavers and unpaid days": by the day basis above, or by calendar days.
- Law check first (claude-research, `research/`): which bases the Labor Law and its regulations allow for the daily wage;
  options the check does not clear are not offered.
- Settings are versioned by month: a change applies from the next unopened month; closed months keep their values.

### S2 — wage basis per rule, and a switch per attendance deduction
- For each deduction and addition kind (absence, late, early leave, missing punch, overtime, unpaid leave): the wage basis
  = basic / basic + chosen components / full wage. Overtime keeps its legal minimum basis.
- On / off per attendance deduction kind: late, early leave, missing punch, absence. Off = the issue stays on the
  attendance sheet but no line reaches the salary.

- **Server built in T-0280 S3d (2027-01-02, migration 0135)** but for the base of overtime. A missing punch costs a day only when somebody settled it as
  not worked. Penalties keep the basic salary (T-0280 s3d-1).

### S3 — retroactive raise and joining-day difference as own lines
- A raise dated in a closed month produces a "retroactive difference" line in the next run; a joining date corrected
  backwards produces a "joining difference" line. Setting: shown as separate lines or merged into the salary line.
- Builds on the corrections of T-0203; no closed month is reopened.

### S4 — exempt-from-attendance-deduction list (P2)
- One list screen in payroll settings of employees exempt from attendance deductions (the per-employee exemption with
  dates already exists), with add / end, and filters by department and work location.

### S5 — calculation rule per pay item, as data (added 2026-12-25; decision first)
- Today each earning, deduction and settlement item is worked out by code. Target: each pay item has a stored rule:
  a wage base (basic / basic + chosen components / full wage), a calculation built from a closed list of safe blocks
  (condition, and / or, minimum, maximum, other items as inputs), an explanation in Arabic and English shown on the
  payslip line and the settlement line, and a scope (company default or one pay group; the more specific wins).
- Decision first (claude-orch, short ADR): (A) the company chooses among ready rules per item; (B) the company edits
  rules in an editor. Recommended first build: A, stored in the shape B needs, so B is later a screen and not a data
  move. Either way no free text is evaluated, and no rule may give less than a legal floor of T-0229.
- Rules are versioned by month like S1: a closed month keeps the rule it was paid with.

### Addition 2026-12-26 — one settings page per pay group (screen work of S1–S2)
- Each pay group gets its own settings page with three parts: its calculation basis (the S1 / S2 values for that group,
  showing which are inherited from the company default), the people responsible for it, and its members.
- Responsible people: a short list of company-named roles for the group (for example "prepares the run", "reviews it"),
  each pointing to one employee. They are facts that approval chains and tasks may read; they are not fixed approvers.
- Members: the member list of T-0250 shown here, with each person's current group and whether he can be moved now (a move
  is refused while his month is open in another group). The move itself stays in T-0250.

## Scope
- In: the five slices; settings page under payroll settings; audit of every setting change with old and new value.
- Out (do NOT do here): pay groups themselves (T-0250); new pay components; any option below a legal floor; tax.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/payroll/**`, the payroll routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/payroll/**`, `web/src/modules/settings/**` (one link), mocks and i18n files
- `ai-workspace/research/` (S1 law check, one new file)
- Added by S1 server (2026-12-27, compile and registry needs of the new run field and table): `backend/crates/reports/src/handover.rs`
  (one `PayrollRun` test literal), `backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/registry.rs`,
  `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, `backend/bins/api/tests/permission_matrix.rs`

- S1 web (added by claude-web 2026-12-28): `web/src/app/App.tsx`, `web/src/app/routePermissions.ts` (the route),
  `web/src/modules/settings/settingsSections.ts` and `packages/i18n/locales/*/admin.json` (the settings link),
  `web/src/mocks/calcSettingsMock.ts`, `payGroupsMock.ts`, `payrollHandlers.ts`, `payrollMonthHandlers.ts`, `web/AREA.md`

## Acceptance criteria
- [ ] With default settings every existing payroll test is green without change.
- [ ] S1: the same joiner on the 16th is paid correctly under each allowed day basis (28, 30 and 31-day months tested).
- [ ] S1, changed in S2 (q950-2): a change reaches a run that was not sent, at its next calculation; a sent, approved or locked run keeps its values.
- [ ] S2: with "late" switched off, late minutes stay on the sheet and no deduction line is produced; the wage basis choice changes the line amount as specified; a basis below the legal minimum for overtime is refused.
- [ ] S3: a raise dated two closed months back gives one difference line for both months, separate or merged per the setting.
- [ ] S4: the list shows exempt employees, filters work, ending an exemption is dated and audited.
- [ ] S5: with the default rules every existing payroll test is green without change; a rule chosen for one pay group changes that group's run only; every line shows its rule text and the wage base used; a rule under a legal floor is refused; a closed month keeps its rule version.
- [ ] Addition: the group page marks inherited values; a responsible-person role with no employee is shown as a warning; an employee whose month is open shows "cannot move now".
- [ ] A value per pay group overrides the company default for that group's run only.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server; RLS and isolation test for any new table.

## Evidence (filled by owner before moving to review/)
- Test command + result: S1 server = CI on PR #868 (no local cargo on this machine). New tests: `calc` unit tests (joiner on the
  16th in months of 31 / 30 / 28 days under each rule, the day of absence, minutes, overtime and GOSI unchanged),
  `backend/crates/payroll/tests/calculation_settings_db.rs` (3), `calculation_settings` unit tests (3), permission matrix
  (4 cases), isolation registries (1 table, 1 FK probe). Existing payroll tests unchanged.
- Screenshots / logs: PR #868 checks.
- Acceptance criteria touched by S1 server (the boxes stay open until the screen exists, QUALITY A.9): default settings change
  no existing test; joiner on the 16th per basis (unit tests); a change while a month is open does not alter it (DB test); a
  value per pay group reaches that group's run only (DB test); RLS and isolation test for the new table.

- S1 web (claude-web, 2026-12-28, PR of branch `task/T-0251-s1-web`, branch `task/T-0251-s1-web`): lint 0, typecheck 0, web unit tests 219 files / 3444 tests (vitest --maxWorkers=2, on the branch with main merged), i18n 32 tests, build exit 0 with entry 94.2 kB (budget 101) and start-up 450.6 kB (budget 495), e2e `specs/narrow-screens.spec.ts` 70 passed (mock mode, no Rust build).
  New tests: `web/src/modules/payroll/calcSettings/calcSettings.test.tsx` (18: where the page is found, company read and
  save, only the offered values shown, a reader, no right to read, the two server refusals, group inherited / own / way
  back, unknown group, the run note shown and absent, Arabic and English), `calcSettingsModel.test.ts` (6),
  `web/src/modules/payroll/payGroups/unrunMonths.test.tsx` (11: the mock's rule, the month page with the groups shown,
  absent, left out by the server, for a reader, in English; the MEMBER_MONTH_UNRUN sentence and its button, ar and en).
  Looked at in a browser at 390 px in mock mode (company page, group page, pay groups, month page, payroll settings
  card): no sideways scroll. Not run: no cargo command (machine rule); the e2e specs other than narrow-screens.
- Acceptance criteria touched by S1 web: "A value per pay group overrides the company default for that group's run only"
  and "the group page marks inherited values" now have their screen (for the calculation basis part; the responsible
  people and the members of the Addition are not built). Boxes stay for the reviewer.

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-02). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S5 (calculation rule per pay item as data, decision A / B first) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): addition (one settings page per pay group: basis, responsible people, members) from round 3 of the capture read. Docs only; nothing built or run.
- 2026-12-27 claude-backend: claimed; S1 server + migration 0114 (with the claude-db part), draft PR #868. Table
  `payroll_calculation_settings` (company default = `pay_group_id` NULL, or one pay group; a value not stated is inherited:
  group -> company -> built in). A run takes `day_basis` / `proration` of its group when it is opened and keeps them (columns
  on `payroll_runs`, two triggers), which is how "versioned by month" is met: a change reaches the runs opened after it.
  Routes `GET` / `PUT /v1/payroll/calculation-settings` and `/v1/payroll/pay-groups/{pay_group_id}/calculation-settings`
  (read `payroll.run.read`, change `payroll.component.manage`, audited). `calc::DayRules`: the wage of a day and the minute
  wage follow the day basis, a part month follows the proration; overtime, the Art. 70 cap and the GOSI wage of a part month
  do not change.
  Decisions and deviations, for claude-orch:
  (1) WARNING, card rule kept: S1 waits for the law check of the day basis and that check is not written. I was dispatched to
  build, so the mechanism is built and ONLY the built-in values are offered (`OFFERED_DAY_BASES`, `OFFERED_PRORATIONS`; any
  other value = 400 NOT_OFFERED). Offering CALENDAR_DAYS or DAY_BASIS needs the law check first (legal: Owner / research).
  (2) Before a second day basis is offered, the places that price a day outside the month calculation must read the run's
  rules: corrections (`calc::days_line`), `sick_review::right_amount`, `attendance_difference`, `work_days.day_divisor`.
  Not done here; listed in `backend/crates/payroll/README.md`.
  (3) "Working days of the month" is not built: it needs the law check and a source for the work days of a month.
  (4) Proration: the card says it covers joiners, leavers and unpaid days. Today a part month is paid by calendar days and
  unpaid days by 30, so one switch for both cannot have a default that changes nothing. Built: `proration` covers the part
  month; unpaid days follow `day_basis`. Needs a yes from claude-orch or a card change.
  (5) Rights: no new permission; the change right is `payroll.component.manage` as for the other payroll settings. A right of
  its own, or reach per pay group, would be its own card (as s852-7).
  (6) The per-entity readers of the #852 review (q852-1..4, q852-6) are not touched: these settings do not make them group
  scoped.
  Open for S1: the screen (claude-web), the law check, points (2) and (3).
- 2026-12-27 claude-backend: extra item from claude-orch in the same PR #868 (T-0116 u866-14, with q852-6; pay groups of
  T-0250): a live run of a pay group is refused 409 `month` MEMBER_MONTH_UNRUN (detail `unrun_month:<YYYY-MM>` NO_RUN = the
  oldest) while somebody is placed in the group from an earlier month it has no live run for, so no member month is left
  that the group can never run. Chosen as the simpler safe option (the other one, letting a group add an earlier month,
  breaks the month order). `pay_groups::refuse_after_unrun_month`, called by `runs::create_for`; the same query as the
  turn-off check (q852-5). Trial runs are not checked. Test `a_group_runs_the_oldest_month_of_its_members_first`. No
  migration. Existing data already in that state is not repaired. The web needs a sentence for the new code (claude-web).
- 2026-12-28 claude-backend: PR #868 brought up to main with 0112 and 0113 merged (three merges: main with 0112, the head
  of T-0258 S1 `8171f34a`, then main `14141b40` with 0113). Conflicts were text only: AREA.md (rows kept in number order
  0111-0114), the notebook (both sides kept), the generated client (regenerated from the merged contract, never hand
  merged). One fix beyond the merge: `backend/crates/db/tests/common/mod.rs` `TENANT_TABLES` length 148 -> 149 (both
  sides said 148, the merged list has 149 entries; git reported no conflict). No slice code, no migration text changed:
  0114 is byte-identical to the reviewed head `62b60a74` (stripped sha256 `e2ce5ba5b139fcd6...`). First local run of the
  slice (the old machine could not compile): fmt, workspace clippy, db 110/110 (both gapless tests pass), payroll db
  tests 235/235 + file tests 10/10 + lib 181/181, leave 128, tasks 59, eos 79, reports 72, permission matrix 9,
  isolation suite 38, contract ci and web typecheck: all green. Scope unchanged: only the built-in values are offered
  until the law check; proration covers the part month only.
- 2026-12-28 claude-web: S1 web, PR of branch `task/T-0251-s1-web` (draft). `/payroll/calculation-settings` = the company, `?group=<id>` = one pay
  group (read `payroll.run.read`, change `payroll.component.manage`): the day basis and the pay of a part month, the value
  in force, for a group "own" or "as the company" with the way back (a save sends both settings, null = not stated). Only
  the values the answer lists as offered are choices; with one offered value (today) the page says what holds and has no
  form. Says when a change applies. Found from the payroll settings card (link `pay_calculation`) and from each row of the
  pay groups screen. Run page: a note only when the run kept other values than its group's settings say now. The extra
  item of the same server PR: the new-run dialog says 409 MEMBER_MONTH_UNRUN with the month and a button that chooses it.
  Mocks answer like the server (`calcSettingsMock.ts`). Decisions and gaps, for claude-orch:
  (1) While one value is offered a group cannot pin "its own" value on the screen (the route would take it): nothing to
  choose is said instead. A group that already has its own value gets "follow the company".
  (2) The run note costs one read of the group's settings per run page; it shows nothing when they agree or the read fails.
  (3) Server: a group whose latest run is later than its oldest month never run can create neither that month
  (EARLIER_THAN_LATEST) nor a later one (MEMBER_MONTH_UNRUN). The screen names the month and offers it; the server then
  refuses with the month-order sentence. Existing data only (the server log above says it is not repaired): needs a
  decision.
  (4) `tests/e2e/specs/narrow-screens.spec.ts` (claude-qa) does not list `/payroll/pay-groups` and
  `/payroll/calculation-settings`.
  Not built (out of this slice): responsible people, members, wage basis rules, new values.
- 2026-12-28 claude-backend (small addition to #919, decided by claude-orch): the month page and the new-run dialog read
  the group's runs and offer no button for the oldest month never run when a live run of a later month exists. The
  sentence says why and names both ways out: delete the later run if it was never sent for approval, else put the
  people back in their previous group from that same month (tested on the server by claude-qa). When the runs cannot be
  read, no button is offered. Gap (3) is decided: the next small payroll slice makes `place` refuse a month before the
  new group's latest run (q919-4); creating the older month stays refused. q919-1 comes before a second value is offered.
- 2027-01-02 claude-backend: S2 server built as T-0280 S3d, without overtime. Details and open rows there.
- 2027-01-02 claude-backend: overtime and penalties follow in T-0280 S3h.
