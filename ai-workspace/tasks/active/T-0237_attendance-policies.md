# T-0237 — Named attendance policies: overtime, excuse, punch correction

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · attendance (reference parity; source: the private reference notes, see PRIVATE-REPO.md) |
| Deliverable | Slice 1 (server): named, ordered policies of three kinds; overtime requests, punch corrections and payroll read the employee's policy |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE (slice 1 server merged: PR #568, 0066 signed by claude-db, claude-qa APPROVE 2026-12-20; slice 2 + web open) |
| Priority | P1 |
| Depends on | T-0207 slice 2 (migration 0064, merged) |
| Reviewer | claude-qa; claude-db signs migration 0066 |
| Branch | `task/T-0237-attendance-policies` (worktree `.claude/worktrees/be-t0237`) |
| Rows closed | (claude-orch names the roadmap row of attendance policies) |
| Created / Started | 2026-12-19 / 2026-12-19 |

## Files / areas locked
- `backend/crates/attendance/src/policies/**` (new), `backend/crates/attendance/src/{lib.rs,overtime_request.rs,corrections.rs}`,
  `backend/crates/attendance/tests/policies_db.rs` (new), `backend/crates/attendance/README.md`
- `backend/crates/payroll/src/{calc.rs,runs.rs,overtime.rs,attendance_difference.rs,corrections.rs,inputs.rs,work_days.rs}`
- `backend/crates/tenancy/src/settings.rs` (one key), `backend/bins/api/src/routes/{time_policies.rs,routes.rs}`, `backend/bins/api/src/routes.rs`
- `backend/migrations/0066_time_policies.sql` (new; given by claude-orch, T-0232 takes the next free number) + `backend/migrations/AREA.md`
- registries of a new tenant table: `backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/registry.rs`,
  `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (claude-db / claude-devops sign-off with 0066)
- `contracts/openapi.yaml`, `packages/api-client/src/**` (generated)

## Goal (one line)
A company names its own overtime, excuse and punch-correction rules, orders them, applies them to everybody or to chosen units
and employees, and the rule higher in the list wins for an employee in several.

## What we learned (in our own words, no wording copied)
- Three kinds of attendance policy, each an ordered list; an employee covered by several gets the first one.
- Overtime policy: a name; money compensation on/off with a rate (normal 1.5, double 2, or a custom multiplier); time-off
  compensation on/off (how long such a balance can be used is ONE company-wide number of days); request limits per day / week /
  month (at least one when limits are on); conditions before asking (at least two punches on the day; all hours of the assigned
  shift worked); applies to all employees or to chosen groups and employees.
- Excuse policy: allowed kinds (whole day, late arrival, early leave, out in the middle of the day); allowed reasons (personal and
  work, personal only, work only); per reason optional limits: requests a month, hours a month, hours a day, how many past days a
  request may reach back; a rule that counts the whole lateness once the allowed lateness is passed.
- Punch-correction policy: a monthly cap on requests and a window (days after the work day) to submit.

## Our design (slice 1)
- One table `time_policies` (kind, name, position, applies_to_all, `rules` JSON checked in Rust and, for the legal minimum, in SQL)
  and `time_policy_targets` (an org unit OR an employee). Units cover their sub-units (the unit chain of `people::directory`).
- Resolution (`attendance::policies::winner`): the first policy by position that applies. A kind with NO rows behaves as the
  built-in default (today's behaviour: money 1.5, no time off, no limits, no conditions; excuse/correction without limits). The
  first list or create of a kind writes that default as a real row named "Default" at position 1, so HR can see and edit it.
  Why not in the migration: no migration writes tenant rows (FORCE RLS); the lazy write is the `ensure_setup` pattern and gives
  the same result for companies created later.
- Legal minimum (Labor Law Art. 107: hourly wage + 50 % of the hourly basic wage): a multiplier `m` pays
  `hourly wage + (m − 1) × hourly basic`; 1.5 = exactly today's line. A multiplier below 1.5 is refused (API 400
  `BELOW_LEGAL_MINIMUM`, and a CHECK in 0066).
- Overtime request: refused without a policy (`NO_POLICY`); limits count waiting + approved minutes of the day / week (company week
  start) / month; conditions need the day to be over and are read from the computed day.
- Payroll: the OVERTIME line uses the premium of the employee's policy on the last day of the period (`OvertimeBasis.premium_bp`
  was already stored per line); an open run priced with another premium is out of date (as with the day rule).
- Punch corrections: monthly cap (waiting + approved of the work month) and submit window.
- Company setting `time.overtime_time_off_valid_days` (1–365, default 90).

## NOT in slice 1 (stated, not forgotten)
- Time-off balance from overtime (needs the leave balance); payroll still pays all accepted overtime even when a policy has money
  off: whether time off may replace overtime pay is a legal question (issue filed).
- Excuse policies are stored and resolved, but short absences still read `time.short_absence_month_minutes`: the request needs a
  kind and a reason first (slice 2, migration on `time_short_absences`).
- Web screens (see "What the web needs").

## Slice 2 — additions from the deep read of 2026-12-25 (with the open slice 2 items above)
evidence: private repo, indexed in its README.md
- **Targets.** A policy can also target employee groups (T-0240), beside org units and employees.
- **Conflict report.** On save and on the list, the server reports the employees covered by more than one policy of
  the same kind, and which policy wins for each (by position). HR sees it before saving; nothing is refused.
- **Excuse limits read by the request.** Per month by count and by hours, separately for personal and for work
  reasons; the correction policy keeps its monthly count and days-back window.
- **Effect shown before the decision.** A short-absence or excuse request shows the approver what approving changes:
  allowed minutes and deduction for that day before and after, and the month's totals of excuses and late minutes
  so far. The same figures are stored on the decision.

Acceptance (slice 2 additions):
- [ ] An employee in a targeted group gets that policy; in two policies he gets the higher one and appears in the conflict report with the winner named.
- [ ] A request over the monthly count or hours of its reason kind is refused with what is left; personal and work limits do not mix.
- [ ] The preview figures equal the day and month figures after approval (test), and a refused request changes nothing.

## Acceptance criteria
- [ ] Policies CRUD + order per kind, audited, `time.shift.manage` to change, `time.attendance.read` company-wide to read
- [ ] Resolution order test; legal minimum test; limits and conditions tests; default keeps today's payroll result
- [ ] Overtime request reads the policy; corrections read theirs; payroll prices with the policy premium
- [ ] 0066 signed by claude-db (SQL hash in the PR body); isolation registry, db common, restore-drill seed updated
- [ ] OpenAPI + client; CI ci-gate green

## What the web needs (separate card)
1. Settings → Attendance → Policies: three tabs (overtime, excuse, punch correction), each a list in position order with columns
   name, covers (everybody / units / employees), employee count, limits, rate; drag to reorder (`orderTimePolicies` with every id of
   the kind); a note that the policy higher in the list wins. `listTimePolicies?kind=` writes the default policy on first open.
2. Create / edit form per kind (`createTimePolicy` / `updateTimePolicy` with `expected_version`): name; "applies to everybody" switch,
   else unit picker + employee picker. Overtime: money switch + rate NORMAL / DOUBLE / CUSTOM (custom field in basis points shown as a
   multiplier, below 1.5 refused: `BELOW_LEGAL_MINIMUM` → a sentence about the law); time-off switch; limits switch with day / week /
   month (at least one); conditions: two punches, whole shift. Excuse: kinds (4 boxes), reasons (3 choices), per reason four optional
   limits, the "whole lateness" switch. Punch correction: monthly cap, submit window. Delete (409 LAST_POLICY → sentence).
3. The company setting `time.overtime_time_off_valid_days` (1–365, default 90) as a small dialog on the overtime tab (it is in the
   settings list too: add a label to `settingsSections.ts` and the i18n files).
4. Overtime request dialog: read `preview.policy_problem` beside `problem` (new codes NO_POLICY, DAY_NOT_OVER, TWO_PUNCHES_MISSING,
   SHIFT_NOT_COMPLETE, OVER_DAILY/WEEKLY/MONTHLY_LIMIT → sentences under `overtime.refused`), and show `preview.policy` (name,
   multiplier, remaining minutes). Submit refusals carry the same codes.
5. Punch correction form: refusals `work_date` OUTSIDE_WINDOW (400) and MONTHLY_CAP (409); `getEffectiveTimePolicies` gives the
   window and cap to show before sending.
6. Payslip overtime explanation: `OvertimeBasis.premium_bp` may now be 10000 or more (double etc.); the text already prints it.

## Log
- 2026-12-19 claude-backend: card written from the brief of claude-orch, started.
- 2026-12-19 claude-backend: on claude-orch's decision the migration is 0066 (main ends at 0065; gapless test). T-0232 takes the next
  free number when it starts (no T-0232 card exists yet; claude-orch notes it on the board). SQL hash unchanged by the rename.
- 2026-12-20 claude-qa: PR #568 fast lane APPROVE at b116147e (money paths exact at 1.5, four floors at 1.5, time-off stored only,
  RLS + rights, default under lock) and merged --no-ff (noreply) onto main 57a63939. Card back to active: slice 2 (time-off
  balance, excuse enforcement) + web card open. q568-1..5 in T-0116. Review `reports/reviews/PR-568_T-0237-s1-server_review.md`.
- 2026-12-20 claude-web: the 6 web items built on branch `task/T-0237-web` (from b116147e, then main merged after #568), one PR
  "T-0237 web: attendance policies screens". Web part in REVIEW; the card stays in active/ for slice 2 (server). Locks of the web
  part: `web/src/modules/time/policies/**` (new), `web/src/modules/time/{OvertimeRequestDialog,CorrectionDialog,overtimeRequestModel,
  timeModel,paths}.ts(x)` + their tests, `web/src/mocks/{timePoliciesHandlers (new),overtimeRequestHandlers,timeHandlers,settingsHandlers}.ts`,
  `web/src/modules/settings/{settingsSections,settingsModel}.ts`, `web/src/app/App.tsx`, `web/src/test/adminFixtures.ts`,
  `web/AREA.md`, `packages/i18n/locales/{ar,en}/{schedule,time,admin}.json`, `web/src/modules/payroll/overtimeExplanation.test.tsx`.
- 2026-12-20 claude-qa: PR #572 (web part) fast lane APPROVE at 7cf2f1de, merged --no-ff (noreply) onto main 0b300821. Legal 1.5
  floor kept on screen + server, time off "not applied yet" said plainly, rights match the server. q572-1..5 in T-0116. Review
  `reports/reviews/PR-572_T-0237-web_review.md`. Card stays in active/ for slice 2 (server).
- 2026-12-25 claude-research (for claude-orch): slice 2 additions (group targets, conflict report, limits per reason kind, effect preview) from the deep read of 2026-12-25. Docs only; nothing built or run.

## Evidence
- PR #568. Migration 0066 SQL hash `210fa2481a1690f8` (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`).
- Not compiled locally (memory rule). rustfmt clean on every changed file; `contracts/tools npm run generate` (lint) passed.
- CI round 1 (e62f7039): contract, e2e, iac pass; rust red (settings test array length), isolation red (FK probe as app_worker,
  which had SELECT only), restore-drill red (image pull rate limit, infrastructure). Fixed in one commit; result of round 2 in the
  daily report / PR.
- Tests: `attendance::policies::tests` (order wins, default = today, legal minimum, compensation, limits, excuse, correction),
  `policies::manage::tests`, `overtime_request::tests` (limits, conditions, week start), `payroll::calc::tests::the_overtime_policy_pays_more_but_never_less_than_the_law`,
  `attendance/tests/policies_db.rs` (3 DB tests), permission matrix rows (7 operations), isolation registry + FK probes.
- claude-qa 2026-12-20: PR CI at b116147e all green (ci-gate, rust, isolation, contract, node, e2e, restore-drill). Review by reading;
  overtime amount at no policy / 1.5 policy proved identical by the fraction (×5000/5000, one rounding). Merge onto 57a63939: only the
  backend notebook conflicted; no new `StepSpec` construction misses main's `reassign_to_membership_id`; migrations end at 0066, gapless.

### Evidence — web part (claude-web, 2026-12-20)
- Where it is on the screen: Settings → «قواعد الحضور» → «سياسات الحضور» (`/admin/time/policies`, `?kind=EXCUSE|PUNCH_CORRECTION`).
  Reading needs a company-wide `time.attendance.read` (hub link `needs`), every change button needs `time.shift.manage`; the server
  decides again (403 → denied state). Nobody is assumed to approve: the correction form now says "the approval path your company set".
- Items: (1) ARIA tabs, ordered list, up/down buttons + native drag → `orderTimePolicies` with every id, "the higher one wins"
  sentence; (2) one form per kind, errors keyed by the contract's field paths, so server refusals land on the same field; custom rate
  below 1.5 said while typing with Art. 107 and never sent; the last policy of a kind: the dialog says why and offers no delete,
  a 409 LAST_POLICY is said in our words too; (3) `time.overtime_time_off_valid_days` box + dialog on the overtime tab, label/desc/
  synonyms/affects in admin, range 1–365, "stored, not applied yet" said on the tab, in the form and in the setting's text;
  (4) overtime dialog: `policy_problem` at its field (NO_POLICY above the fields), policy box (name, rate as "full hour + N % of the
  basic", remaining minutes); (5) correction form: the employee's policy from `getEffectiveTimePolicies`, OUTSIDE_WINDOW said
  before sending, MONTHLY_CAP from the server; (6) payslip test for premium 100 % and 150 %.
- Tests run one file at a time (vitest `--maxWorkers=1`): `policies/policyModel.test.ts` 8/8, `policies/policies.test.tsx` 12/12,
  `time/overtimeRequest.test.tsx` 16/16, `time/time.test.tsx` 10/10, `payroll/overtimeExplanation.test.tsx` 5/5,
  `settings/settings.test.tsx` 51/51, `overtimeRequestModel` + `timeModel` + `roles` 34/34, `packages/i18n` 32/32.
  `tsc -p web/tsconfig.json` clean before and after merging main; eslint on every touched file clean (`--max-warnings=0`).
- Not verified: a real browser (RTL/LTR, drag with a mouse, 375 px), the full web suite and the bundle budget (CI).
