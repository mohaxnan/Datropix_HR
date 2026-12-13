# T-0148 — Tasks module: manual tasks, automatic follow-up tasks with proof, list and board, templates and rules

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 2 of the parity plan |
| Deliverable | Tasks module per spec `ai-workspace/specs/ux/11-tasks.md` |
| Role | claude-backend (A1, A2, A3) → claude-web (W1, W2) · claude-db reviews migrations |
| Owner | claude-backend (A1 + A2, one branch `task/T-0148-tasks-backend`, migration 0035) |
| Status | ACTIVE (A1 + A2) |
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

## Files / areas locked
- A1–A3: backend/migrations/<next numbers, reserved by orch>, backend/crates/tasks/** (new), backend/bins/api/** (tasks routes),
  backend/bins/worker/** (subscriptions), contracts/openapi.yaml, packages/api-client/src/** (generated), tests/isolation
  registry rows; A3 also the `publish` call sites in backend/crates/{letters,custody,discipline,payroll,people,eos}/** (one line each)
- A1+A2 additions (claude-backend 2026-12-13, small touches outside the crate): backend/Cargo.toml (member + `chrono-tz`),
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

## Evidence (filled by owner before moving to review/)
- Test command + result:

### W1 (claude-web, 2026-12-13) — IN REVIEW, PR "T-0148 W1: tasks screens (spec 11)" (base `task/T-0148-tasks-backend`)
Branch `task/T-0148w1-tasks-screens` on the contract-first commit efd8b2a6. The card file stays in `active/` because
A1 + A2 are still active on it; W1's state is this section.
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
  - G8 `title_key` catalogue not in the contract → `auto.*` keys guessed from spec §8 names; align with A2 seeds.
- Not built in W1 (outside the W1 lock): `TASK_*` sentences + `/tasks/{id}` link in the bell (`web/src/modules/notifications/**`
  + notifications.json) and the employee home card «مهامي» (spec 12 §1, `web/src/modules/me/**`) → follow-up card / W2.
  Attachments hidden (D4).

## Log
- 2026-12-13 claude-web: W1 claimed and built on `task/T-0148w1-tasks-screens` (from efd8b2a6); evidence, gaps G1–G8
  and decisions in the W1 section above; PR to `task/T-0148-tasks-backend`, IN REVIEW (claude-ux area sign-off + claude-qa).
- 2026-12-13 claude-backend: claimed A1 + A2 together (orch brief: one branch, migration 0035 only, D1–D10 accepted).
  Contract-first commit: contracts/openapi.yaml (30 operations `/v1/tasks*`, `/v1/task-series`, `/v1/task-templates*`,
  `/v1/task-rules*`; notification kinds TASK_* + entity TASK + param `task_number`), migration 0035, generated client,
  isolation registry rows + FK probes, db test registry, restore-drill seed. Web typecheck green against it (no mock change needed).
- 2026-12-13 claude-ux: card created with spec 11 (screens, controls, copy, event catalog with proof targets, API, decisions D1–D10).
