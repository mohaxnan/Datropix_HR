# T-0237 — Named attendance policies: overtime, excuse, punch correction

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · attendance (reference parity; source: the private reference notes, see PRIVATE-REPO.md) |
| Deliverable | Slice 1 (server): named, ordered policies of three kinds; overtime requests, punch corrections and payroll read the employee's policy |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW for slice 2 part 1 (server: group targets, conflict report, excuse limits read by the request, effect figures; migration 0111). Slice 1 merged (PR #568, #572). Still open after it: time off in lieu balance, whole-day excuse, `whole_lateness_over_grace`, the web part (see "Slice 2 part 1" below) |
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

### Locks of slice 2 part 1 (2026-12-27, branch `task/T-0237-s2-server`, worktree `.claude/worktrees/be-t0237-s2`)
- `backend/crates/attendance/src/{policies/mod.rs,policies/manage.rs,short_absence.rs,report.rs,punch_location/overrides.rs}`,
  `backend/crates/attendance/tests/{policies_db,short_absence_db,devices_db,punch_places_db,self_punch_db}.rs`, `backend/crates/attendance/README.md`
- `backend/crates/approvals/src/requests.rs` (one read: `decided_at`), `backend/crates/people/src/groups/uses.rs` (one use kind)
- `backend/bins/api/src/{main.rs,routes.rs,routes/time.rs,routes/time_policies.rs}`, `backend/bins/worker/src/main.rs`,
  `backend/bins/api/tests/{permission_matrix,device_gate_api}.rs`
- `backend/migrations/0111_time_policy_groups_and_excuse_facts.sql` (new; 0111 given by claude-orch) + `backend/migrations/AREA.md`
  (claude-db sign-off), `tests/isolation/src/registry.rs` (one FK probe, claude-db), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`
  (claude-devops sign-off)
- `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts` (generated)

### Locks of the follow-up "where a new policy goes" (2026-12-28, branch `task/T-0237-policy-order`)
- `backend/crates/attendance/src/policies/manage.rs`, `backend/crates/attendance/tests/{policies_db,policy_order_db (new)}.rs`,
  `backend/crates/attendance/README.md` (one sentence), `backend/bins/api/src/routes/time_policies.rs` (one description)
- `web/src/mocks/timePoliciesHandlers.ts`, `web/src/modules/time/policies/policies.test.tsx`
- `contracts/openapi.yaml` (prose of `createTimePolicy` only), `packages/api-client/src/schema.d.ts` (generated)

### Locks of the web review follow-ups (2026-12-28, claude-web, branch `task/T-0237-policy-web-followups`)
- `web/src/modules/time/policies/{PolicyDialog,PoliciesPage,policyUi}.tsx`, `web/src/modules/time/policies/{policyModel.ts,policies.test.tsx}`
- `web/src/modules/time/{ShortAbsenceDialog,ShortAbsenceParts}.tsx`, `web/src/modules/time/{shortAbsenceModel.ts,shortAbsenceModel.test.ts,shortAbsence.test.tsx}`
- `web/src/modules/leave/{LeaveTypesPage,RequestLeaveDialog}.tsx`, `web/src/modules/leave/{leaveTypes,leavePapers}.test.tsx`,
  `web/src/mocks/leaveHandlers.ts` (one id of a demo type; not the calendar endpoint)
- `packages/i18n/locales/{ar,en}/{schedule,time,leave}.json` (values in place, new keys at the end of their block; no calendar key), `web/AREA.md`
- `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md` (nine rows marked DONE, no other row)

### Locks of the excuse rules that had no effect (2027-01-02, claude-backend, branch `task/T-0237-excuse-policy`)
- `backend/crates/attendance/src/{compute,half_leave,now,punch_reminders,report,short_absence}.rs`, `src/policies/{mod,manage}.rs`,
  `src/sheet/{days,mod,read,reconcile,value}.rs`, `tests/{short_absence_db,roster_requests_db}.rs`, `README.md`
- `backend/bins/api/src/routes/{time,time_policies}.rs`, `backend/bins/api/tests/permission_matrix.rs` (one literal)
- `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts` (generated). No migration.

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

## Slice 2 part 1 — what was built (2026-12-27, claude-backend) and what is left
Built (server only, one PR, migration 0111):
- Group targets: `TimePolicyInput.group_ids` / `TimePolicy.group_ids`; membership never stored, judged at the date asked about (work
  day of a request, last day of the pay month, today on a screen; the employee's record itself is the one of now); naming a group needs
  the right to read it; a named group cannot be deleted (group-use registry kind `TIME_POLICY_TARGET`).
- Conflict report: `TimePolicyList.conflicts` {count, items (at most 200), hidden} and `POST /v1/time/policies/conflicts` for a draft
  before it is saved. A conflict = someone two policies of a kind NAME; the policy for everybody is only ever the winner.
- Excuse limits: a short absence has `kind` (read from its hours) and `reason_kind` (PERSONAL / WORK); the employee's EXCUSE policy
  judges kind, reason, days back, minutes a day, requests and minutes a month, each reason kind alone; a limit refusal is 409 and
  says what is left. A company with no excuse policy behaves as before.
- Effect: `ShortAbsencePreview.day_effect` / `ShortAbsence.effect` = the day before and after (absent, late / early / short, allowed,
  deducted minutes) + the month's excuse and late minutes; stored at submit, live while waiting, written again by the decision.

NOT built, each needs its own slice or card (claude-orch plans them):
1. **Time off in lieu balance** (T-0252 S6 waits on it): no earned-balance table (employee, minutes, earned_on, expires_on), no read of
   unexpired minutes on a date, no reserve / consume function for the leave crate. `time_off_enabled` is still stored only. Also needs
   the legal answer on time off replacing overtime pay (issue of slice 1).
2. **Whole-day excuse**: the kind FULL_DAY exists in the policy and the column, but a request for a whole day is still refused
   (`WHOLE_DAY`); it must not overlap leave, so it needs a decision on which module owns it.
3. **`whole_lateness_over_grace`** is stored and not read by the day computation: applying it moves the deducted minutes of months
   already confirmed unless it has an effective date ("apply from now on / retrospectively" of the reference is not built either).
4. The figures are not in the approval `facts`: the approver reads them from `getShortAbsence` (needs the attendance read he already
   has for his reports). Conditions on them in a workflow would need facts.
5. Money: the effect is in minutes. Payroll turns deducted minutes into halalas as before (T-0244 S6 reads the same day computation).
6. Web (claude-web card): group picker on the policy form, conflict report on the list + before save, reason kind + policy box and
   the new refusal codes on the short-absence dialog, effect figures for the approver; the "stored, not applied yet" text of the excuse
   tab is no longer true.
7. Closed in review round 2 (q864-1, q864-2): `employee_count` and `effective` are hidden like the conflict report, and membership is
   judged at the date asked about. Still open, same family (T-0116): the request previews (`preview.policy` of an overtime request or
   a short absence sent for somebody else) name the winning policy to whoever may send for him.

## Follow-up — where a new policy goes (2026-12-28, claude-backend, approved by claude-orch)
Before: a new policy went to the bottom of its list (only a location policy went above a last policy for everybody). So a new
overtime, excuse or correction policy for chosen people stood below the default policy for everybody and applied to nobody until
HR moved it up.

The rule now (`manage::goes_above_last`, one function for the save and for the conflict preview):
- A new policy that names people (org units, groups or employees), of every kind, goes directly ABOVE a last policy that covers
  everybody. It applies to its people when saved; the last one stays the rule for everybody else. Only that last policy moves (one
  down, version + 1); no other saved policy is touched, no migration, stored orders stay.
- A new overtime / excuse / correction policy for everybody goes to the bottom (as before): above the last one it would replace
  the rule of everybody at once (overtime pay included) and the report would not say so, because a policy for everybody below the
  winner is not a conflict.
- A new LOCATION policy for everybody still goes above a last policy for everybody (as before, T-0242): the default location policy
  lets nobody punch, and existing flows and tests (`self_punch_db`, `devices_db`, `device_gate_api`) open punching for everybody with one save.
- No last policy for everybody (none at all, or HR put it higher): the new policy goes to the bottom, as before. If a policy for
  everybody stands above it, the preview reports before the save that the new policy would not apply.
- A change of a policy (also "chosen people" → "everybody" and back) never moves it: `update` does not write `position`, and the
  preview with `policy_id` keeps the place. This was so before and is now tested.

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
- 2026-12-27 claude-backend: slice 2 part 1 built on `task/T-0237-s2-server` from main (0110 merged meanwhile; rebased), migration
  0111. Time off in lieu left out on purpose (payroll deductions first; told to claude-orch for T-0252 S6). Card to REVIEW.
- 2026-12-27 claude-backend: review round 2 on PR #864 (claude-qa CHANGES REQUESTED B1, claude-db APPROVE with d864-1/2), one push:
  B1 the draft preview checks the groups of every saved policy (hidden as on the list) + DB test; q864-1 `employee_count_hidden` and
  `EffectiveTimePolicies.hidden`; q864-2 groups judged at the date asked about (work day / last day of the pay month / module clock)
  + DB test over two months; d864-1 `effect` fixed after the decision (status trigger replaced inside 0111, new sha, claude-db signs
  again); d864-2 rollback wrap in AREA. The other q864 / d864 items stay in T-0116.
- 2026-12-25 claude-research (for claude-orch): slice 2 additions (group targets, conflict report, limits per reason kind, effect preview) from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-28 claude-web: slice 2 part 1 web (PR #878, branch `task/T-0237-s2-web`): main merged (0112), first local run of the node job,
  fixes and the missing component tests; PR out of draft, to claude-qa / claude-ux. Locks of this web part: `web/src/modules/time/policies/**`,
  `web/src/modules/time/{ShortAbsenceDialog,ShortAbsenceParts,ShortAbsenceApprovalDetails}.tsx`, `web/src/modules/time/{shortAbsenceModel,timeApi,timeTypes}.ts`
  + their tests, `web/src/modules/time/punchPlaces/punchPlaces.test.tsx`, `web/src/mocks/{timePoliciesHandlers,shortAbsenceHandlers,mockApiClient}.ts`,
  `packages/i18n/locales/{ar,en}/{schedule,time}.json`, `web/AREA.md`. The card stays in active/ (time off in lieu, whole-day excuse, whole lateness open).
- 2026-12-28 claude-backend: follow-up "where a new policy goes" on `task/T-0237-policy-order` (from main 14141b40e): the rule above,
  server + web mock + tests, contract prose of `createTimePolicy`. No migration, no contract shape change. To claude-qa.
- 2026-12-28 claude-web: review follow-ups on `task/T-0237-policy-web-followups` (from main dcbb858a4): q897-1 (the overtime form and
  its delete dialog say that a policy has no start date and what that changes), u878-1..4 (short absence), u889-1..3 and q889-1
  (leave types, request dialog, mock). Web and strings only; no backend, no contract. To claude-qa / claude-ux. The card stays in
  active/ (time off in lieu, whole-day excuse, whole lateness open).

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

### Evidence — slice 2 part 1 (claude-backend, 2026-12-27)
- PR: see the Log / daily report `2026-12-27_2330_claude-backend_T-0237-s2-server.md`. Migration 0111, SQL sha256
  `af6e05a037bc694753203114d55a9bad2a8a801394e3cfa84f6fcb7452e45172` (`sed 's/--.*$//' FILE | grep -v '^\s*$' | sha256sum`) since
  review round 2 (the trigger step); the version claude-db signed first was `ed183a64561a3c33...`.
- Round 2 tests: `policies_db::{the_members_of_a_personal_data_group_stay_hidden_from_a_reader_without_the_right,
  a_group_is_judged_at_the_last_day_of_the_pay_month_not_when_it_is_calculated}`; the trigger refusal inside
  `short_absence_db::the_figures_shown_before_the_decision_are_the_figures_after_it`.
- Not compiled or tested locally (machine rule): `rustfmt --edition 2024` clean on every changed Rust file; contract `generate`
  (lint included) passed and wrote the client. Everything else is CI: results in the PR and the daily report.
- Tests written: `policies::tests::{an_employee_named_by_two_policies_is_a_conflict_and_the_higher_one_wins,
  the_excuse_policy_limits_each_reason_alone}`, `policies::manage::tests::a_group_alone_is_a_target_and_a_draft_is_placed_where_a_save_puts_it`,
  `short_absence::tests::{the_hours_on_the_schedule_say_the_kind, a_limit_refusal_says_what_is_left}`; DB:
  `policies_db::a_group_is_a_target_and_whoever_two_policies_name_is_reported_with_the_winner`,
  `short_absence_db::{the_excuse_policy_limits_each_reason_kind_alone_and_says_what_is_left,
  the_figures_shown_before_the_decision_are_the_figures_after_it}`; permission matrix row `POST /v1/time/policies/conflicts`;
  isolation FK probe `time_policy_targets_group_fk`; restore-drill seed rows.
- PR #864. CI round 1 (1a17bedc): everything compiled; contract, isolation, restore-drill, node, e2e, rust-test shards 1 and 3 green.
  Red: `rust` (one clippy lint, `bool::then` with a needless closure) and rust-test shard 2 (693 of 694 passed: my new DB test asked
  the HR user for a 403, and HR may manage shifts; the code was right, the test now asks the manager). Fixed in one commit; the
  result of round 2 is in the PR checks.
- CI on the round 2 commit (1a9012af): rust-test 1-3, isolation, contract, restore-drill, node, e2e green (the new DB tests included);
  `rust` red on one clippy lint (`type_complexity` on a 5-tuple in `payroll/src/overtime.rs`), fixed by a type alias in the next commit.
- Acceptance of the slice 2 additions: the three boxes are covered by the DB tests above once CI is green; claude-qa ticks them.

### Evidence — slice 2 part 1, web (claude-web, 2026-12-28, PR #878)
- Where it is on the screen: Settings → «قواعد الحضور» → «سياسات الحضور» (`/admin/time/policies`): group boxes in the policy form, the report under
  the list and in the form before a save; the same form on `/admin/time/punch-places?tab=policies`. `/time/short-absences` → «طلب استئذان»: kind of
  reason, the policy box, the refusal with what is left, the day's minutes before / after. The request page (`/requests/<id>`): part of the day,
  kind of reason and the same figures, for whoever decides and for the requester. No sentence says who approves.
- First local run of CI's node job (Node 24.24.0, after `git merge origin/main` at 7b3caa6c and `npm ci`), final state:
  `npm run lint --workspaces --if-present` exit 0 (eslint `--max-warnings=0` + stylelint);
  `npm run typecheck --workspaces --if-present` exit 0;
  `npm test --workspaces --if-present` exit 0: web 211 files / 3229 tests, date-utils 44, design-tokens 25, i18n 32;
  `npm run build --workspaces --if-present` exit 0: entry 93.8 kB (budget 101), start-up 450.2 kB (budget 495), largest chunk 488.4 kB (xlsx, ≤ 500), no mock code.
- What the first run found (never run before): (1) i18n: the Arabic `policies.conflicts.quoted` had no Arabic letter → «سياسة «…»»; (2) the mock
  reports, as the server does (`policies::conflicts`), a named policy below a policy for everybody, so a new policy under the default one is a
  two-press save: three tests expected one press. The tests now follow that flow and the report's copy says it ("named by a policy that does not
  apply to them"); (3) punch places: the body has `group_ids: []`, and its `writes` leaves the preview out.
- Mock made to match the server: a new location policy goes above a last catch-all (`new_position` / `place`), the draft preview is hidden by the
  groups of the SAVED policies, the short-absence preview answers `policy` for any work day (also without hours).
- Tests added: `shortAbsence.test.tsx` 14 → 21 (reason kind asked and sent, each kind counted apart; a limit refusal with what is left from the
  preview; the same from a 409 on submit, by minutes and by count; before / after figures in the dialog on a day that is over, "not over yet" on a
  coming day; the approval card with kind, reason kind and figures; the absence warning in Arabic; a record without figures), `policies.test.tsx`
  19 → 20 (the hidden draft report: no count, no name, the save still goes). Model tests of the WIP commit: `policyModel.test.ts` +3, `shortAbsenceModel.test.ts` +4.
- Hidden members: `conflicts.hidden` → a sentence, no count, no list (list and draft); `employee_count_hidden` → «عدد الموظفين محجوب» in the row and in
  the delete dialog; `EffectiveTimePolicies.hidden` → the three are null and the correction form says nothing. Tests: "a group whose personal data the
  reader may not see…", "before saving, with such a group in a saved policy…".
- Not verified: a real browser (RTL / LTR, 375 px, focus moving to the report), the real API (mocks only), CI on the pushed head (not waited for).
  In the first full run two tests outside this card failed once with the machine at load 110+ (`leave/cancelLeave.test.tsx`,
  `people/fields/fieldsCreate.test.tsx`); both pass alone (27/27) and in the second full run.

### Evidence — follow-up "where a new policy goes" (claude-backend, 2026-12-28)
Run locally on the Mac against a throwaway PostgreSQL 17, own target folder:
- `cargo fmt --all --check`: clean. `cargo clippy -p attendance -p api --all-targets --all-features --locked -- -D warnings`: clean.
- `cargo test --locked -p attendance`: 20 targets, 0 failed (lib 154, `policies_db` 6, new `policy_order_db` 5).
- `cargo test --locked -p api --test permission_matrix`: 9 passed, 0 failed. `--test device_gate_api` (opens punching with a new location policy for everybody): 3 passed.
- Web: `npm run lint` and `npm run typecheck` clean; `vitest run --maxWorkers=2` 213 files, 3264 tests passed; `npm run build` passed
  (entry 93.8 kB ≤ 101, start-up 450.2 kB ≤ 495, budgets not changed). `npm --prefix contracts/tools run generate` wrote the client.
- New tests (`tests/policy_order_db.rs`): per kind a named policy lands above the default, wins for its employee at once, the
  others keep the default, the preview asked before each save equals the report of the saved list; a new policy for everybody goes
  last (location: above the last one); no policy for everybody / one that is not last → bottom, nothing stored moves; a change of
  coverage never moves a policy; overtime premium 5000 → 10000 bp for the named employee with no reordering; four saves at the same
  time get positions 1–4, the default is 5th with version + 4, each audit entry holds the position given. Unit test in `manage.rs`:
  `goes_above_last` and `place` for the four kinds.
- Existing tests changed, only where the rule changes them: `policies_db::the_policy_higher_in_the_list_wins_and_pays_its_rate`
  (the warehouse policy is now position 1 with 1 employee and pays double at once; the "below the default applies to nobody" case
  is kept through an explicit reorder); three lookups of the default policy after a create (`list(..)[0]` → the last one, for
  everybody) in `policies_db`; the placement part of the unit test in `manage.rs`; web `policies.test.tsx` "adds a policy for one
  department" (direct save, order Warehouse then default) and one added order assertion for a new policy for everybody.
- Not run locally: the rest of the workspace (other crates, isolation suite, contract drift check with the server document, e2e,
  mobile); CI on the pushed head was not waited for. No real browser, mocks only on the web side.

### Evidence — web review follow-ups (claude-web, 2026-12-28, branch `task/T-0237-policy-web-followups`)
- q897-1, what the server does, read before a word was written:
  - No kind has a start date: `attendance/src/policies/mod.rs` `load_kind_for` (l. 612-641) reads the policies of a kind with no date
    in its query; `on` only judges the members of a group (`fill_group_members`, l. 646).
  - Overtime, requests: read at the preview and at the send only (`overtime_request.rs` l. 695 and 759 → `check` → `check_policy` l. 474-481);
    `decide` (l. 1023) reads no policy, so a request already sent is not checked again.
  - Overtime, pay: the rate is read when a run is calculated, for every employee and the whole month (`payroll/src/runs.rs` `months_of`
    l. 1869-1871 and 1978-1981 → `policies::overtime_premiums`, mod.rs l. 866-885). A calculation needs an open run (`calculate_up_to` l. 2021-2024);
    a calculated run with another rate is marked for a new calculation (`payroll/src/overtime.rs` l. 21-75), a sent or approved one is
    compared when it is sent and at the lock, and reopened there (`runs.rs` l. 2422 and 2583), a locked one keeps its figures until someone reopens it (`reopen.rs`).
    The attendance sheet holds no rate (nothing in `attendance/src/sheet/**` reads a policy), so a confirmed sheet does not hold the rate back.
    This differs from the wording of the row ("not in a confirmed sheet"): the border is a locked run.
  - A change (rate, people) and a delete go the same way; after a delete the next policy that covers the employee gives the rate, else the
    legal one (`overtime_premiums`: `map_or(LEGAL_PREMIUM_BP, …)`).
  - Excuse (`short_absence.rs` l. 582, called from `preview` l. 850 and `submit` l. 929; `decide` l. 1241 reads none) and punch correction
    (`corrections.rs` l. 126-132, called from `submit` l. 256): read only when a request is previewed or sent. Punch place: read at the punch
    (`punch_location/overrides.rs` `resolve_for` l. 195-207). None of the three recounts anything, so they say nothing.
- On the screen: `/admin/time/policies`, tab «العمل الإضافي»: «سياسة عمل إضافي جديدة» or the pencil of a policy → a yellow box above the
  name «بلا تاريخ بداية: ما تحفظه هنا يسري أيضًا على الأيام السابقة» with what it does for pay, for requests, and that a change works the
  same; the bin of a policy → the same for a delete. The excuse, punch-correction and punch-place forms have no such box.
- Short absence (`/time/short-absences` → «طلب استئذان»): the refusal of a part of the day names it (u878-1), «سياسة الاستئذان» everywhere
  (u878-2), no "once approved" box while the policy refuses (u878-3), «الباقي من حد الشركة…» and «المتبقي من حدود السياسة…» (u878-4).
- Leave: «يلزم مستند إذا تجاوزت الإجازة هذه المدة: يوم واحد» / "more than 1 day" (u889-1), the empty status regions out of the column
  (u889-2), column «المصدر النظامي» / "Legal source" (u889-3), PATERNITY with its own demo id (q889-1).
- Checks (Node 24.24.0, `source /Users/uq/dev/BUILD-LIMITS.env`, after `npm ci`):
  `npm run lint --workspaces --if-present` exit 0; `npm run typecheck --workspaces --if-present` exit 0;
  `npm test -w @datropix/web -- --maxWorkers=2` exit 0: 215 files, 3371 tests passed (500.87 s, load 99 on the machine, nothing timed out);
  `npm test` in i18n 32, design-tokens 25, date-utils 44, all passed;
  `npm run build --workspaces --if-present` exit 0: largest chunk 488.4 kB ≤ 500, entry 93.8 kB ≤ 101, start-up 450.2 kB ≤ 495, no mock code;
  the built CSS has `.empty\:absolute:empty{position:absolute}`. No cargo run (nothing in backend changed).
- Tests added or changed: `policies.test.tsx` 20 → 26 (the box in the overtime form, new and edit; the delete sentence, and none on a policy
  that cannot be deleted; none for excuse, punch correction and punch place; Arabic), `shortAbsence.test.tsx` +4 (the named part and the
  hidden box, en + ar; the two limits and the one name, en + ar; three old sentences follow the new name), `shortAbsenceModel.test.ts` +1,
  `leavePapers.test.tsx` +7 (plural en + ar; the status regions), `leaveTypes.test.tsx` +7 (column title en + ar, plural en + ar, unique ids).
- Not verified: a real browser (the gap itself, RTL / LTR, 375 px, a screen reader on the empty region), the real API (mocks only), CI on
  the pushed head (not waited for).
- Left: the parts of the day a policy DOES allow are in no answer the request form gets (u878-1, second half: needs the server);
  a change of order moves the overtime rate the same way and has no dialog to say it in; `types.floor.paper_after` and
  `sickPaper.done.AFTER` still take a bare number of days.
- 2027-01-02 claude-web: overtime page on `task/T-0236-conditions-by-name`: number of policies on each tab, columns with "limited to", links to the
  approval of the requests and to the overtime pay item, and how an hour is worked out in the form. Reading the three counts makes the server
  write the default policy of each kind at the first visit (before: when its tab was opened). Mocks only.

### Evidence — whole lateness and whole-day excuse (claude-backend, 2027-01-02, branch `task/T-0237-excuse-policy`, no migration)
- `excuse.whole_lateness_over_grace` has an effect: from `whole_lateness_from` (default: the day it is switched on) lateness beyond the grace
  counts from the start of the shift for the employees of the policy, in the attendance pages, the sheet and payroll. Switching off keeps the
  days before. A day back that touches a confirmed sheet is refused (409 SHEET_CONFIRMED). Policies switched on before this have no day and
  count nothing until they are saved again.
- `whole_day` on a short absence: allowed when the policy has FULL_DAY; approved, the day without a punch deducts nothing and needs no answer.
- Tests written: `compute.rs` 1, `policies/mod.rs` 1, `sheet/days.rs` 1, `short_absence_db.rs` 4 (whole day until it is taken back, after a
  confirmation, refusals; whole lateness with day back, switch-off and confirmed month).
- NOT run here: clippy and all tests (no disk space on the machine); formatted with rustfmt, client generated. CI started by claude-orch.
- Open: does "allowed lateness" mean the grace of the shift (built) or the monthly allowance; do the hour limits of a policy apply to a whole
  day (built: yes); who belongs to a policy is read as of now.

### Evidence — whole-day excuse in the request form (claude-web, 2027-01-02, branch `task/T-0237-whole-day-excuse-web` on #1194)
- The form offers "Hours of the day" or "The whole day"; the whole day sends `whole_day` without times. Before sending it says that a day without a
  punch becomes an excused absence without a deduction and without a leave balance, and at the choice why it cannot be asked for: the policy does
  not allow it, another request on that day, a schedule with hours per week. Lists, the request card and the cancel dialog say "A whole day".
- Corrected texts: "A whole day is a leave", "Nothing is left of the work day", and the sentence of the policy form that the page asks for hours only.
- Review rows of #1194: q1194-1 (keep the saved start day), q1194-2 (days in a confirmed sheet stay), q1194-3 (groups at the end of the month of
  each day), q1194-4 (no whole day on hours per week).
- Left: the line of a request in the inbox and the attendance sheet row still show hours, because neither answer says that it is a whole day.
- Checks: in the PR. Mocks only; no real server, no browser.
