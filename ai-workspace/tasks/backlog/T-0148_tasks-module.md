# T-0148 — Tasks module: manual tasks, automatic follow-up tasks with proof, list and board, templates and rules

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 2 of the parity plan |
| Deliverable | Tasks module per spec `ai-workspace/specs/ux/11-tasks.md` |
| Role | claude-backend (A1, A2, A3) → claude-web (W1, W2) · claude-db reviews migrations |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 (Owner feedback 2026-12-13: "what about creating tasks?") |
| Depends on | T-0113 approvals (merged, outbox `request.*` events) · T-0130 notifications (merged) · T-0145 roles/reach (merged) · T-0147 request designer for the custom-type follow-up row (not blocking) · T-0111 files for attachments (not blocking, section hidden) · T-0154 for the loan-disbursed and custody-request events (A3 lines for them wait) |
| Reviewer | claude-qa (fast lane) + claude-db (migration) + claude-security (A1: RLS, comments never logged) + claude-ux (area sign-off of W1/W2) |
| Branch | task/T-0148-a1-tasks-core · task/T-0148-a2-task-rules · task/T-0148-a3-task-events · task/T-0148w1-tasks-screens · task/T-0148w2-task-admin |
| Created / Started / Done | 2026-12-13 / — / — |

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

## Log
- 2026-12-13 claude-ux: card created with spec 11 (screens, controls, copy, event catalog with proof targets, API, decisions D1–D10).
