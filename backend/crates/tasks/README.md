# crates/tasks — المهام (T-0148 A1 + A2, UX spec 11, migration 0035; T-0199 slice 1, migration 0045)

Layer 4 (composes people, access, approvals, alerts, tenancy, jobs). What lives here:

| File | What |
|------|------|
| `model.rs` | API shapes (contract tag `tasks`) |
| `tasks.rs` | list (MINE / GIVEN / ALL / RECEIVED), summary counts, one task + the caller's actions, create (incl. repeat), edit, timeline |
| `actions.rs` | take / start / wait / done / reopen / cancel / close-unproven / remind / reassign / bulk — every action locks the row (`FOR UPDATE`) first |
| `checklist.rs`, `comments.rs` | checklist (last tick closes a CHECKLIST task), comments + mentions |
| `series.rs` | repeating tasks (D7) |
| `templates.rs`, `rules.rs` | templates and rules; seeded per company on first use; the event catalog is data (`rules::CATALOG`; its request events come from the request kind descriptors, `approvals::kinds`, T-0234) |
| `engine.rs` | job `tasks.rule.apply` on `request.*`, `record.state_changed` and `task.closed`: idempotent rule tasks, Rule P proof, source cancel, the next lines of a plan |
| `results.rs` | what a task gives back: the request-form fields and their checks (`approvals::form`) under the names `result_fields` / `result` |
| `runs.rs` | one run per rule + event with its plan frozen, one step per decided line; the log `GET /v1/task-rule-runs`, and the two numbers `GET /v1/task-progress` for the requester and the deciders |
| `exit_plans.rs` | exit plans (T-0258 S1, migration 0113, `/v1/exit-plans`): a plan = a rule on event EOS_CASE_OPENED + one `exit_plans` row (audience, DRAFT / PUBLISHED / ARCHIVED, default); `choose` = the one plan a leaver gets (named > audience rules > everyone > default; among equals the default, then the oldest); `GET /v1/exit-plan-match` shows it |
| `company_tasks.rs` | the company's own list of tasks (T-0209, migration 0179, `/v1/company-tasks`): name, module, one assignee (person or role); the nine ready ones are examples, seeded once, which the company changes or removes |
| `chain_tasks.rs` | the tasks an approval path opens: a rule on the private event `REQUEST_CHAIN_APPROVED` without lines + `approval_chain_tasks`; `rule_of` fills its lines with the tasks as they are at the approval |
| `upcoming.rs` | what a waiting request will open and for whom, worked out by the engine's own functions |
| `doers.rs` | who does a task and who stands in for a person who has left (HR admins, then owners); the engine and the pages ask the same functions |
| `daily.rs` | job `tasks.daily.run` (schedule `tasks.daily`, hourly): occurrences, due soon / today / overdue / escalation in the company's timezone |
| `report.rs` | the tasks report |
| `records.rs` | port `RecordReader`: the api reads a linked record through its module with the CALLER's rights (D3) |
| `reach.rs` | who may read / act / assign (D5, D6) |

Rules that must hold:
- **Rule P**: a RECORD task closes only by `record.state_changed` (or `request.approved` for a linked request)
  or by `close-unproven` (permission + reason 10–500, audited, mark forever). `done` → 409 NEEDS_PROOF.
- **Rule S**: subject / requester / creator / assignee are separate columns.
- A line comes after a line above it and is decided once per run, from the run's own plan: no loop, and an edited
  rule changes nothing that is running. A done task with a line after it does not reopen.
- A person in `result_receiver_ids` who is nothing else to the task sees its result only (`tasks::only_result`, list rows `only_result_row`, the notice carries
  the task number alone). The view RECEIVED refuses filters on what its rows hide.
- The rule of an approval path is no rule of the rules screen: `rules::list` / `update` leave it out. One task of the company is changed in
  one place and counts on every path for what opens from then on; a running plan keeps its own lines.
- Details, comments, reasons and results never in logs, audit values, notifications (TASK_* carry `task_number` only) or job payloads.
- No task action changes a payroll run, a loan or an end-of-service case: this crate does not depend on them.

For card part A3: a module announces a record state by publishing, in its own transaction,
`record.state_changed` `{record_type, record_id, state, cancelled?}` (codes of `TaskRecordType` /
`rules::CATALOG` proof states). Then enable the matching seeded rule. `PAYROLL_RUN` publishes `LOCKED` (opens the task "pay the
salaries", with `legal_entity_id`, and after a month opened again `source_ref` and `employee_id`) and `PAID` (proves it), T-0150. `REQUEST` with `cancelled: true` = what was approved is taken
back: it ends every open automatic task made from that request and proves nothing, the approval stays APPROVED (T-0223).

`EOS_SETTLEMENT` publishes `EXIT_CONFIRMED` with `source_ref` = the exit case and `employee_id` = the leaver when the case is
confirmed (the ONE exit plan that fits him opens its tasks, once per case) and `EXIT_CANCELLED` with `cancelled: true` and the
same `source_ref` when a confirmed case is cancelled (its open tasks end), T-0258. The rules API refuses the exit event
(400 `event_code` USE_EXIT_PLANS) and does not list the rules behind plans: a plan is the only way to give an exit its tasks.

Must NOT live here: another module's SQL (use its public services), UI text, settings definitions (tenancy).
