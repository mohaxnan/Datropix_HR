# T-0209 — Richer rules: facts of the employee, yearly dates, more actions, task figures

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Tasks and requests |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | T4, T14, T15, T16, T17, T18, T20, R9 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0199 slice 1 with its screen, tried by the Owner. Email: T-0173 |
| Reviewer | claude-qa |
| Branch | task/T-0209-richer-task-rules |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
HR writes "for grade five and above, ask the general manager too" or "one month before the work anniversary, open this task", and reads how many tasks were late this month.

## What exists today (code read at ea3cb9e2, nothing run)
- Rules and templates on the server; result, next task and log come with T-0199.
- Conditions know the legal entity and the unit of the employee only, in task rules and in approval paths.
- The figures (`/v1/tasks/report`) and the templates (`/v1/task-templates`) exist on the server without a screen.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Page of task figures: done, late, closed without proof. Page of task templates: write, change, archive (the new task form offers templates, but nobody can make one) | claude-web |
| 2 | Facts of the employee in conditions, one list for approval paths and task rules: job title, contract kind, length of service, probation; grade after T-0200 slice 3 | claude-backend → claude-web |
| 3 | Yearly dates as a start (work anniversary and others), each once per person and year | claude-backend → claude-web |
| 4 | More actions: email through T-0173; approve a small request by itself, never money (T-0160); list of task kinds with one fixed doer | claude-backend → claude-web |

Out (do NOT do here):
- A second rule engine.
- Conditions on salary, religion or health.

## Missing in cards that are being built (their card files are on open branches)
- **T-0199**: none of its slices holds the figures page, yearly dates, employee facts beyond entity and unit, approval by a rule, or task kinds with a fixed doer. Its slice 5 names email as a need; the email action itself is slice 4 here.
- **T-0199**: its list of screens (section 8) has no page for task templates (slice 1 here), and does not name "2 of 3 tasks done" beside the
  approved request, which its own decision D1 promises (T19). The second belongs to its slice 1: please add it there.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/{tasks,approvals}/** (one shared list of facts), backend/bins/worker/** (dates), web/src/modules/{tasks,approvals}/**, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open the figures: the late tasks of the month. Write a template with three steps and use it in a new task.
2. Write a path with a condition on length of service and try it on two invented employees.
3. Set a task for work anniversaries: it opens once, also when the job runs twice.

## States and error cases
- A fact is missing in the file: the condition is "not met", and the log says which fact is missing.
- 29 February: the day before in other years.
- The fact changes while the request runs: the path stays as it began.

## To check at the official source
- Whether nationality may be a condition at all: UNVERIFIED, counsel first. Not in slice 2 until then.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The same fact gives the same answer in an approval path and in a task rule (test).
- [ ] A yearly date never opens two tasks for one person and year (test).
- [ ] No money request is approved by a rule (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.

## Evidence: company tasks and the tasks of an approval path (2027-01-02, claude-backend)
- Branch `task/T-0209-company-tasks-server`, migration 0179. The company's own list (`/v1/company-tasks`), the tasks of a path
  (`/v1/approvals/chains/{chain_id}/tasks`) and what a waiting request will open (`/v1/approvals/requests/{request_id}/tasks-after-approval`).
  Same engine, no second one; the tasks of a request type are unchanged.
- A task of a person who has left opens for the HR admins, or for the owners when there is none; the answers say it beforehand.
- Who may open a request reads the titles and the doers of what will come (T-0199 D8 gave the requester two numbers only; those stay for tasks
  that are open).
- Left out: paths of a pay group, an order or conditions between the tasks of a path, copying the tasks with a copied request type.
- Draft PR #1168. 0179 signed by claude-security. A task may wait for its assignee (it opens for the stand-in role). Review round 1: q1168-1 to -3
  repaired (a reader is told no more than by the request itself), to be checked again; q0179-2, q1168-4 and q1168-5 stay rows. Release order: the
  worker before the api (q1168-5).

## Evidence: company tasks, web part (2027-01-02, claude-web)
- Branch `task/T-0209-company-tasks-web`, joined with the server at f8a7c9fd0 (`task/T-0236-type-switches`).
- Page `/tasks/company` (settings, "Requests and tasks"): tasks by module, add, change, switch off, delete, the doer changed in the row, where each
  task is used, a notice for tasks whose doer has left or that have nobody, with who stands in.
- Approval paths of a request type: a column and a drawer with the tasks of each path, in order. A waiting request lists the tasks that will open.
- Mock data only: nothing was tried against a real server. Not built: notices as an action of a path.
- Checks: tsc, eslint, stylelint, build with its size limits, i18n tests, tests of tasks, roles, approvals, settings, app and payroll settings; pictures in
  Arabic and English at 1440 and 390.
- Roles page: deleting a role that a company task or something else names has a sentence of its own (ROLE_ON_TASK, ROLE_NAMED).
- A waiting request: a list that is not whole (`withheld`) says only that; without `tasks.rule.manage` a task shows the role that gets it, not that somebody is missing.
- A task that requests still wait for on a removed path cannot be deleted (409 WAITING_REQUESTS): the dialog says so and offers to turn it off.
