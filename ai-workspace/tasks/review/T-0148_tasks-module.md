# T-0148 — Tasks module: manual tasks, automatic follow-up tasks with proof, list and board, templates and rules

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 2 of the parity plan |
| Deliverable | Tasks module per spec `ai-workspace/specs/ux/11-tasks.md` |
| Role | claude-backend (A1, A2, A3) → claude-web (W1, W2) · claude-db reviews migrations |
| Owner | claude-backend (A1 + A2, one branch `task/T-0148-tasks-backend`, migration 0035) |
| Status | REVIEW (A1 + A2; A3, W1, W2 open) |
| Priority | P0 (Owner feedback 2026-12-13: "what about creating tasks?") |
| Depends on | T-0113 approvals (merged, outbox `request.*` events) · T-0130 notifications (merged) · T-0145 roles/reach (merged) · T-0147 request designer for the custom-type follow-up row (not blocking) · T-0111 files for attachments (not blocking, section hidden) · T-0154 for the loan-disbursed and custody-request events (A3 lines for them wait) |
| Reviewer | claude-qa (fast lane) + claude-db (migration) + claude-security (A1: RLS, comments never logged) + claude-ux (area sign-off of W1/W2) |
| Branch | task/T-0148-a1-tasks-core · task/T-0148-a2-task-rules · task/T-0148-a3-task-events · task/T-0148w1-tasks-screens · task/T-0148w2-task-admin |
| Created / Started / Done | 2026-12-13 / 2026-12-13 (A1 + A2) / — |

## Goal
One place for "what must be done, by whom, by when, about whom". Tasks opened by events close by the linked record's
state (Rule P), never only by a tick; the employee concerned is shown apart from the requester, creator and assignee.

## Parts (each one agent session; order = dependencies)
| Part | Role | Scope (spec sections) | Depends on |
|------|------|-----------------------|------------|
| A1 core | claude-backend | migration: `tasks`, `task_checklist_items`, `task_comments`, `task_events`, `task_series`; contract + API §11.3 for manual tasks (list/summary/detail/create/edit/actions/reassign/checklist/comments/events/bulk/series stop); permissions §11.3; settings `tasks.*`; daily job (series, due-soon/today/overdue, escalation); notification kinds `TASK_*` + entity `TASK`; isolation tests | — |
| A2 templates + rules engine | claude-backend | `task_templates`, `task_rules` (+ plan lines); `/v1/task-templates`, `/v1/task-rules`; outbox subscriber that creates tasks idempotently (`rule_id + source_id + line`); proof matcher (closes RECORD-mode tasks on state events, 409 NEEDS_PROOF on manual done); `close-unproven`; auto-cancel on source cancel; seed rules of §8.1 that use **existing** events (`request.approved` for leave / letter / loan / custom types) | A1 |
| A3 module events | claude-backend | publish the new outbox events of §11.4 from letters, custody (acknowledged / returned), discipline, payroll runs, people HIRE, EOS created/cancelled, documents expiring; seed the matching rules + the onboarding and exit plans (§8.2); EOS gate `CLEARANCE_OPEN` + `eos.clearance.override` | A2 (+ T-0154 B1 for loan disbursed / custody request events) |
| W1 screens | claude-web | `/tasks` list (3 tabs, chips, filters, bulk), board view with keyboard «نقل إلى», task drawer/page with proof box, Rule S people, checklist, comments with @mention, timeline, new-task dialog with repeat; nav item + badge; Today tiles; employee home card hook (spec 12 §1) | A1 contract |
| W2 admin + panels | claude-web | `/tasks/templates`, `/tasks/rules` (rule editor, plan lines), `/tasks/report`; «المهام المرتبطة» panel on loan, custody, letter, violation, payroll run, EOS case, employee profile; EOS clearance strip «إخلاء الطرف: n من m»; spec 10 §3.5 follow-up row switched on | A2 contract (+ A3 for plans) |

**Later addition (2026-12-26, backlog, not part of A1–W2; P2, size S):** one "waiting for me" inbox that gathers, for the
signed-in user, everything he must act on — requests to review, his open tasks, attendance months to confirm, pay-run
steps, contracts and documents near expiry, open compliance issues (T-0271) — grouped by kind with a count, how long the
oldest item has waited, and one action per kind that opens the right screen; the same list as a home widget. Check the
Today page (`web/src/modules/today/**`, `backend/crates/today/**`) first and extend it rather than build a second inbox.
Needs its own part and file locks from claude-orch before anyone builds it.

## Files / areas locked
- A1–A3: backend/migrations/<next numbers, reserved by orch>, backend/crates/tasks/** (new), backend/bins/api/** (tasks routes),
  backend/bins/worker/** (subscriptions), contracts/openapi.yaml, packages/api-client/src/** (generated), tests/isolation
  registry rows; A3 also the `publish` call sites in backend/crates/{letters,custody,discipline,payroll,people,eos}/** (one line each)
- A1+A2 additions (claude-backend 2026-12-13, small touches outside the crate): backend/Cargo.toml (member + `jiff`),
  backend/crates/alerts/src/kinds.rs (TASK_* kinds, entity TASK, param `task_number`), backend/crates/access/src/pools.rs (new:
  role pool members) + one `pub mod` line, backend/crates/approvals/src/requests.rs (one read fn for the rule engine),
  backend/crates/tenancy/src/settings.rs (4 `tasks.*` keys, group ALERTS), backend/crates/db/tests/common/mod.rs,
  tests/isolation/** (rows, probes, fixture), infra/monitoring/restore-drill/synthetic-seed-tenant.sql (seed rows only),
  bins/api/tests/permission_matrix.rs (rows)
- W1: web/src/modules/tasks/** (new), web/src/app/App.tsx + layout/NavLinks.tsx (route + nav item), web/src/modules/today/** (tiles),
  packages/i18n/locales/{ar,en}/tasks.json
- W2: web/src/modules/tasks/admin/**, panels in web/src/modules/{loans,custody,letters,discipline,payroll,eos,people}/** (panel mount only),
  web/src/modules/approvals/** (follow-up row only)

## Acceptance criteria
- [ ] Spec 11 §13 checks 1–12 pass, with test names in Evidence
- [ ] Comments and details never appear in logs, notifications or CSV (test); notifications carry title + number only
- [ ] Isolation tests for every new table; contract first; rule changes and close-unproven audited
- [ ] Payroll confirmation and EOS confirmation remain manual clicks (no task action changes those records)

## Decisions taken by claude-ux (defaults, recorded for orch)
D1 Rule P (record-proven close; override permission + reason + badge) · D2 four separate people · D3 task readable without
record access, facts hidden · D4 attachments after T-0111 · D5 reassignment rules · D6 who may assign to whom · D7 repeat
lead time, old occurrences stay open · D8 calendar days · D9 exit plan blocks sending the EOS settlement, override with reason ·
D10 violation-statement task closes as «انتهت المهلة». Details in spec §12.

## Build decisions A1 + A2 (claude-backend 2026-12-13; D1–D10 accepted by orch)
- B1 New layer-4 crate `tasks`; it depends on access, alerts, approvals, audit, jobs, people, tenancy only — NOT on
  payroll / loans / eos / letters / custody / discipline (so no task action can change them). Linked-record facts
  come through the port `records::RecordReader`, implemented in the api (`routes/tasks.rs::ApiRecords`) by calling
  each module's own `get` with the caller's rights (403/404 → `access: false`, D3).
- B2 Crate dependency `jiff 0.2.46` (Unlicense OR MIT, maintained; already in the lock via another crate) with the
  bundled tz database (`tzdb-bundle-always`) to resolve the company timezone (`general.timezone`); unknown id →
  Asia/Riyadh. (`chrono-tz` was tried first: cargo-deny flags it unmaintained.)
- B3 Settings `tasks.remind_before_days` 1 (0–7), `tasks.overdue_repeat_days` 3 (1–14), `tasks.escalate_after_days`
  3 (0–30, 0 = off), `tasks.repeat_lead_days` 3 (0–30) in group ALERTS (no new `SettingGroup` value → no contract
  enum change, no clash with T-0158; the hub may move them later).
- B4 People are memberships (`*_membership_id`); the subject is an employee. Pool = `pool_role_id` with
  `assignee_membership_id` NULL; taking keeps the pool role (hand-back possible, D5).
- B5 Proof: `proof_mode` RECORD/CHECKLIST/SELF + `proof_state`; `closed_as` PROVEN/CHECKLIST/SELF/UNPROVEN (DONE) and
  MANUAL/SOURCE_CANCELLED/WINDOW_ENDED (CANCELLED, D10). DB CHECKs enforce Rule P; trigger keeps the origin immutable,
  forbids reopening a PROVEN task and requires version +1 per change.
- B6 Concurrency: every action locks the task row (`FOR UPDATE`); second actor gets 409 STATE_CHANGED; optional
  `version` in the body refuses stale screens (instead of an If-Match header).
- B7 Engine job `tasks.rule.apply` subscribed to `request.approved/rejected/cancelled` and a new generic event
  `record.state_changed {record_type, record_id, state, cancelled}` (A3 modules publish it). Idempotent: unique
  `(rule_id, source_ref, rule_line)` + `ON CONFLICT DO NOTHING`; closes/cancels only open rows.
- B8 Event catalog, seeded rules, default assignees and due triggers are DATA (`rules::CATALOG`, `task_rules` rows),
  per orch note 2. A2 events available: REQUEST_APPROVED, LEAVE_APPROVED; LOAN_APPROVED / LETTER_APPROVED and the A3
  events are listed `available: false`. Seeded rules `loan_disburse` (hr_admin pool; finance role missing) and
  `letter_issue` (hr_officer pool) are seeded **disabled** until their proof event exists (no task waits for a proof
  that cannot come); A3 / T-0154 enable them.
- B9 Plan lines carry `blocks_settlement` (default false) + `termination_reasons` / `contract_types` (orch note 1);
  lines with conditions are skipped until A3 supplies EOS facts; the gate itself is A3.
- B10 Daily job runs hourly at :15 (schedule `tasks.daily`, created lazily on list / summary / create); due-today from
  09:00 company time; dedupe keys per (task, kind, due date, day) make re-runs add nothing.
- B11 D6: anyone → himself; without `create_any` → own team + direct manager; pools need `create_any` or `manage`;
  a linked record must be readable by the creator.
- B12 Module gate `tasks.task.create` (every default role) on every endpoint → a member without a role gets 403.
- B13 Notifications TASK_* (10 kinds incl. TASK_ESCALATED) + entity TASK + optional param `task_number` (title read
  live by the UI, never stored). List search `q` covers title and number (subject-name search left for W1 via the
  subject filter — logged as a follow-up).
- B14 CSV export of tasks is not in §11.3 → not built (nothing to leak); the report is JSON.

## Evidence (filled by owner before moving to review/)
A1 + A2 (claude-backend, 2026-12-13). Machine had ~1 GB free: only bounded crate checks locally (orch brief); the api /
worker build, the DB tests, the contract drift check and the isolation suite run in CI `ci-gate`.
- `cargo check -p tasks --tests -j 1` → Finished (0 errors; compiles access, alerts, approvals, tenancy, people, jobs changes).
- `cargo clippy -p tasks --tests -j 1 -- -D warnings` → clean (after 3 fixes).
- `cargo fmt --all` applied. `npm --prefix contracts/tools run generate` → lint clean, client written;
  `npm --prefix contracts/tools run typecheck` and `npm --prefix web run typecheck` → green against the contract.
- NOT run locally: `cargo check/clippy -p api -p worker`, any DB test, `contracts/tools check` (needs the api build),
  `tests/isolation`. CI result: see the PR.
- Tests written (CI): `crates/tasks/tests/tasks_db.rs`
  · `an_approved_loan_opens_one_record_proven_pool_task_that_closes_only_by_its_record` — §13.1 (re-delivered event →
    one task; done → 409 NEEDS_PROOF; `record.state_changed` → PROVEN; PROVEN never reopens), §13.2 Rule S, §13.3
    concurrent take (exactly one wins, 409 STATE_CHANGED), §13.9 D3 (no facts without record read);
  · `closing_without_proof_needs_the_permission_and_a_reason_and_is_reported` — §13.4 (403, reason 10–500, report, audit
    holds no reason text);
  · `a_rejected_request_cancels_its_open_automatic_tasks` — source cancel;
  · `an_employee_assigns_only_to_himself_and_his_direct_manager` — D6 on the server, past due refused, 404 for strangers;
  · `a_checklist_task_closes_on_the_last_tick_and_reopens_within_30_days` — §13.5;
  · `overdue_notices_on_day_one_and_four_escalate_on_day_three_and_reminders_are_limited` — §13.6 (fixed clock, company
    timezone, due-today from 09:00, idempotent re-run, remind once per 24 h, notice carries the number only);
  · `comment_text_never_reaches_a_notification_and_only_readers_hear_of_a_mention` — §13.10 privacy;
  · `a_monthly_series_creates_the_next_occurrence_lead_days_early_and_stops` — §13.11;
  · `a_member_without_a_role_is_refused_everywhere`.
  Unit tests: model codes, time zone / short months, overdue cadence, series rules, catalog consistency, placeholders,
  store derived flags, request→event mapping. Permission matrix: 8 rows + `TASK_OWNED` exemptions (23 per-task ops tested
  in the crate). Isolation: 8 `TenantTable` rows, 23 `FkProbe`s, 4 new `FkTarget`s; db `TENANT_TABLES` 59 → 67; restore
  drill seed.
- §13 checks 7, 8, 12 are web (W1) / A3 (exit plan) — not in this part.
- Payroll / EOS confirmation stay manual: the `tasks` crate does not depend on payroll, loans or eos (Cargo.toml).

### W1 (claude-web, 2026-12-13) — IN REVIEW, PR "T-0148 W1: tasks screens (spec 11)" (base `task/T-0148-tasks-backend`)
Branch `task/T-0148w1-tasks-screens` on the contract-first commit efd8b2a6, then merged with the A1 + A2 head 3ab146aa
(contract delta = rule-line fields only, no W1 effect). The card (in `review/` since A1 + A2) is shared; W1's state is
this section.
- Local (low-memory machine: tsc, eslint on changed files, single test files only):
  - `tsc -p web/tsconfig.json` → 0 errors · `eslint --max-warnings=0` on modules/tasks, modules/today, app, mocks → clean
  - `vitest run src/modules/tasks/tasksModel.test.ts` → 18/18 · `src/modules/tasks/tasks.test.tsx` → 13/13
  - `packages/i18n` vitest → 30/30 · `today.test` + `App.test` + `lazyNamespace.test` → 32/32 · `routing.test` +
    `myPermissions.test` → 9/9 · `me.test` → 20/20
  - Full web suite, build, bundle budget, e2e narrow-screens: CI only (not run locally).
- Spec 11 §13 checks covered by web tests: 1 (proof box, no «تم الإنجاز», link to the loan — `a record-proven task
  explains why…`), 2 (Rule S people), 4 (close without proof needs 10+ chars, badge shown), 7 (board «نقل إلى»
  refuses «منجزة» with [فتح السجل]; one column at 390, no drag), 9 (`hides the record facts when the record is out of
  reach`), 12 partly (plural overdue line, task number LTR). Checks 3, 5, 6, 8, 10, 11 are backend behaviour.
- Built: `web/src/modules/tasks/**` (TasksPage, TaskBoard, TaskBulk, TaskDetail, TaskChecklist, TaskComments,
  TaskTimeline, TaskDialogs, NewTaskDialog, TaskRoutePage, TaskNavBadge, tasksModel/Api/Types/Ui, useTaskDirectory),
  route `/tasks` + prefix `/tasks/`, nav item «المهام» with badge (`nav_badge`, «99+»), Today `TasksCard` (all_overdue /
  all_pool tiles), lazy namespace `tasks` (ar + en), MSW `mocks/tasksHandlers.ts` (contract shapes via `satisfies`),
  e2e narrow-screens routes `/tasks`, `/tasks?view=board`, `/tasks?tab=all`, `/tasks/<loan task>`.
- Reused: approvals `FormDialog`, `MemberField`, `usePaged`, `LoadMore`, `TableRegion`, `Badge`; people
  `useVisibleEmployees`; ui `DrawerContent`, `DropdownMenu`. Drag = native HTML5 drag events (same as the request
  designer's FormTab) — **no new npm package**.
- Lock additions (my zone, needed to wire the module): `packages/i18n/{src/tasks.ts,src/index.ts,package.json,test/i18n.test.ts,AREA.md}`,
  `packages/i18n/locales/{ar,en}/common.json` (`nav.tasks`, `nav.tasksBadge`), `web/src/mocks/{tasksHandlers.ts,mockApiClient.ts}`,
  `web/AREA.md`, `tests/e2e/specs/narrow-screens.spec.ts` (asked by the brief).
- Decisions taken (defaults, for review): URL params `tab=mine|given|all`, `view=board` (the API's own `view` is the tab);
  layout remembered per viewer in localStorage `datropix.tasks.layout` when the URL has no `view`; phone filters are a
  toggled panel «تصفية (n)», not a bottom sheet; subject / assignee / proof filters load their pickers only when
  «تصفية إضافية» is opened; bulk only in «أسندتها» / «الكل» (or with `tasks.task.manage`); the record link in the new-task
  dialog is pre-filled by the opening page (`/tasks?new=1&record_type=…&record_id=…`, for W2 panels), there is no free
  record search; checklist editing shown to the creator / assignee (from `actions` start / done / wait / edit);
  automatic titles render `title_key` with `{{employee}}` = subject name, unknown keys fall back to `title`.
- Contract gaps (no endpoint invented — listed for claude-backend / W2):
  - G1 No "people I may assign to" list: the person picker uses `GET /v1/access/users` (needs `platform.user.read`);
    managers / employees without it get a reference box (+ the server's 422 OUT_OF_REACH). Same for @mention candidates.
  - G2 `TaskListItem.record` has no record number → list rows show the source, not «سلفة #L-118».
  - G3 No series read (`GET /v1/task-series/{id}`) → the page says «تتكرر» but cannot describe the rule.
  - G4 List has no "closed since" filter → board «منجزة» = DONE list filtered by `updated_at` ≤ 14 days on the client.
  - G5 `TaskEvent` from/to values are raw ids for people/roles → timeline shows a short reference, not a name.
  - G6 No list of record types / states that accept `close_on_record`, and no proof-target wording per rule → the proof
    box uses `proof_state` codes mapped in `proof_state.*` (unknown code shown raw); `tasks.warn.assignee_no_access`
    can't be shown (no reach check endpoint).
  - G7 No tasks CSV export endpoint → the «⋮ تصدير CSV» menu is not built (W2 owns the ⋮ menu: templates / rules / report).
  - G8 `title_key` catalogue, fact codes and proof states are not enums in the contract → the web strings were aligned
    by hand with the A1 + A2 code (13 `tasks.auto.*` seeds in `rules.rs`, fact codes in `routes/tasks.rs`, proof states
    DISBURSED / ISSUED / ACKNOWLEDGED / RETURNED / STATEMENT_SUBMITTED / OBJECTION_DECIDED / REVIEWED / LOCKED / RENEWED /
    APPROVED / DECIDED); a new code shows raw until a string is added. Proposal: enums in the contract.
  - G9 `q` does not search the subject name yet (backend follow-up) although the search box says «اسم موظف».
- Not built in W1 (outside the W1 lock): `TASK_*` sentences + `/tasks/{id}` link in the bell (`web/src/modules/notifications/**`
  + notifications.json) and the employee home card «مهامي» (spec 12 §1, `web/src/modules/me/**`) → follow-up card / W2.
  Attachments hidden (D4).

### Gaps closed in #389 (claude-backend, orch 2026-12-13: one PR for A1 + A2 + W1)
- G1 CLOSED — `GET /v1/tasks/assignees?q=` (`listTaskAssignees`): exactly whom D6 allows (himself, direct manager, own team;
  with `create_any` every active employee with a user it covers; ≤ 50, himself first) + role pools only with `create_any` /
  `manage`. Web: `useTaskDirectory` uses it (person picker, reassign, bulk, @mention candidates) — no more reference box
  for managers / employees; no `GET /v1/access/users` from the tasks screens.
- G3 CLOSED — `Task.series` (optional `TaskSeries`): the page writes the rule («شهريًا · في اليوم 1 من الشهر · المرة القادمة …»).
- G5 CLOSED — `TaskEvent.from_person / to_person / from_role / to_role` (optional) for taken / reassigned / returned to
  pool; the timeline shows names.
- G9 CLOSED — `q` also matches the subject's name / code (`people::insights::ids_matching_name`), only narrowing rows the
  caller already sees.
- Bell CLOSED — TASK_* sentences (ar/en, with the task number) and entity TASK → `/tasks/{id}` in `notificationsModel`.
- Still open (listed): G2 record number in list rows, G4 "closed since" filter, G6 close-on-record catalogue / reach check,
  G7 CSV export, G8 codes as contract enums, employee home card «مهامي».

### W2 evidence, part 1 (claude-web, 2026-12-16, branch `task/T-0148-w2-rules`, PR #449)
Order of orch 2026-12-16: 1 task rules in the settings, 2 tasks after the approval (request type and request page), 3 templates and the
joining plan, 4 the report. This part = 1 + 2.
- `/tasks/rules` «المهام التلقائية» (`tasks.rule.manage`): each rule reads when / if / open; add, edit, switch on and off; only available
  events can be chosen, the others are listed as «لم تتوفر بعد» and their rules cannot be switched on.
- Request type › «بعد الاعتماد: المهام والإشعارات»: the rules the server would apply to this type (its own, shared, for all types), add one
  bound to the type, edit, switch. Saved at once, apart from the type's draft.
- Request page: «المهام التي فتحها الطلب» on an approved request: title, for whom, state, due date, link to the task.
- Ways in: settings hub card and search words, button on the Tasks page, menu entry of the request types list, link on the request page.
- For T-0199: a step is one block (`admin/LineFields.tsx`: what, for whom, by when); «opens after», condition and result fields go there.
  Fields of a line that the form does not know are sent back as they were (`ruleModel.ts`, `stored`).
- Checked claims: rules, templates, tasks after an approval and the report exist on the server. The joining plan does not work today
  (event `EMPLOYEE_HIRED` is not raised).
- What the server lacks (nothing worked around):
  - W2-1 Only `REQUEST_APPROVED` and `LEAVE_APPROVED` are raised, 2 of 13 events. Loan, letter, custody, hiring, leaving, payroll,
    document and violation rules cannot run (part A3).
  - W2-2 Due kind `EVENT_DATE` is counted from the day of the approval, as `AFTER_EVENT` (`engine.rs`, `create_lines`). The form does not offer it.
  - W2-3 `{record_number}` and `{date}` are always empty in an automatic title. The form names `{employee}` only.
  - W2-4 A rule gives ids without names for a person and a role. `GET /v1/tasks/assignees` lists at most 50 people, so a person beyond them
    shows as «شخص لا يظهر اسمه لك». Its `roles` are empty for a rule manager without `tasks.task.create_any` or `tasks.task.manage`.
  - W2-5 `TaskListItem` has no rule, so the request page cannot say which rule opened a task.
  - W2-6 A requester or approver without `tasks.task.read` cannot see the tasks of his own request, only those assigned to him. The page says so.
  - W2-7 `SettingsSection` has no value for task rules: the web adds the card itself, by permission.
  - W2-8 Steps with `termination_reasons` or `contract_types` are skipped (A3); the list says so.
  - W2-9 A rule cannot be deleted, only switched off.
  - W2-10 The engine takes text, checklist and priority from a template, not its assignee and due days. The form copies those two when the template is picked.
  - W2-11 No check whether the assignee may read the record (`tasks.rule.warn_access`, see G6).
- Tests: see the daily report of this part.

## Log
- 2026-12-26 claude-research (for claude-orch): later addition (one "waiting for me" inbox, extend the Today page) recorded under Parts from round 3 of the capture read. Docs only; nothing built or run.
- 2026-12-16 claude-qa: PR #449 (W2 part 1, rule screens) fast lane APPROVE @ 1922918f, merged to main --no-ff (noreply; only the web
  notebook conflicted, both kept). First-time check: "request approved → task for that person, due in 3 days" can be built alone
  (event «يُعتمد طلب نهائيًا», «لمن» = «الموظف المعني نفسه», days 3); page and hub card need `tasks.rule.manage`; Arabic and English
  texts for every event, choice and error, no codes shown except the `{employee}` token. Backlog q449-1..7. Card stays in review
  (W2 parts 2 and 3).
- 2026-12-16 claude-web: W2 part 1 (task rules, tasks after an approval) built; evidence above; PR #449.
- 2026-12-14 claude-security: PR #389 (A1 + A2 + W1, incl. #390) fast-lane review APPROVE, no blocker; merged locally
  to main (noreply, --no-ff). A1 DONE, A2 DONE, W1 DONE — ci-gate green on 3f4fbfa4. Card stays open for A3 and W2.
  Hardening + open gaps G2/G4/G6/G7/G8 + employee home card → T-0116 s389-1..12.
- 2026-12-13 claude-backend: orch — #389 is the single PR for A1 + A2 + W1. Merged `task/T-0148w1-tasks-screens`;
  CI fixes (enum codes literal for the contract drift, `jiff` instead of `chrono-tz` for cargo-deny, no version trigger
  for the isolation suite, roles labels); gaps G1 / G3 / G5 / G9 + bell closed (above). Web touched only where the gap
  needed it (tasks module, notifications model/ui, locales, tasks mock). A3 not started.
- 2026-12-13 claude-web: W1 claimed and built on `task/T-0148w1-tasks-screens` (from efd8b2a6, then merged 3ab146aa);
  evidence, gaps G1–G9 and decisions in the W1 section above; PR to `task/T-0148-tasks-backend`, IN REVIEW
  (claude-ux area sign-off + claude-qa).
- 2026-12-13 claude-backend: A1 + A2 built (server, worker, tests); orch notes applied (plan-line `blocks_settlement` +
  condition lists as data; A3 not started). Follow-ups: subject-name search in `q`; record readers for IDENTITY_DOCUMENT /
  EMPLOYEE (link only today); enable seeded loan / letter rules in A3 / T-0154. Card → review/.
- 2026-12-13 claude-backend: claimed A1 + A2 together (orch brief: one branch, migration 0035 only, D1–D10 accepted).
  Contract-first commit: contracts/openapi.yaml (30 operations `/v1/tasks*`, `/v1/task-series`, `/v1/task-templates*`,
  `/v1/task-rules*`; notification kinds TASK_* + entity TASK + param `task_number`), migration 0035, generated client,
  isolation registry rows + FK probes, db test registry, restore-drill seed. Web typecheck green against it (no mock change needed).
- 2026-12-13 claude-ux: card created with spec 11 (screens, controls, copy, event catalog with proof targets, API, decisions D1–D10).
