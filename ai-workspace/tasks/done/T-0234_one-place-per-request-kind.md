# T-0234 — One place per request kind

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · maintainability step (Owner direction 2026-12-19) |
| Deliverable | Slice 1: one `RequestKindDescriptor` per built-in request kind, read by approvals, tasks and the worker. No behaviour change |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (slice 1, PR #562 merged 2026-12-19); slices 2 and 3 written below, NOT built (claude-orch to card them) |
| Priority | P2 |
| Depends on | — (main at c77a7a6a). No migration, no API change |
| Reviewer | claude-qa |
| Branch | `task/T-0234-request-kind-registry` (worktree `.claude/worktrees/be-t0234`) |
| Rows closed | none: a refactor, nothing new on the screen |
| Created / Started / Done | 2026-12-19 / 2026-12-19 / 2026-12-19 (slice 1) |

## Goal
Owner direction (2026-12-19): maintainability first. An architecture that is easy to change beats any fixed decision. After Jisr
parity a flexible builder (n8n-like) for requests, tasks and automation will come, and integrations (government services,
ClickUp, …) must bring actions that tasks can run through APIs. Not now: now only the smallest step that makes those easy later,
with NO behaviour change.

Before this card a new request kind with its own effect touched about 7 places by hand (checked on main c77a7a6a):
1. the module crate: `BuiltinType` + default steps (e.g. `loans/src/lib.rs:123-148`) and `ensure_builtin_type` (`approvals/src/config.rs:1041`);
2. `approvals/src/money.rs`: `MONEY_TYPES` / `MONEY_MODULES` / `OTHER_BUILTIN_TYPES`, `pay_facts`, `share_fact`;
3. `approvals/src/request_names.rs`: `BUILTIN` (module + condition facts);
4. `bins/worker/src/main.rs`: the decision job registered AND its subscriptions written out by hand, one block per module;
5. `tasks/src/rules.rs`: the request part of `CATALOG`;
6. `tasks/src/engine.rs`: `REQUEST_EVENTS` and the `module_record` match;
7. `tasks/src/model.rs`: `TaskSource` / `TaskRecordType` (only for a new source / record type: these are API enums).

## Slice 1 (this PR): one list of descriptors
`backend/crates/approvals/src/kinds.rs`: `REQUEST_KINDS: &[RequestKindDescriptor]`, one per kind: `code`, `module`, `money`,
`pay_facts`, `share_fact`, `condition_facts`, `record_type` (code of `TaskRecordType`), `task_event` (code, source, proof state,
due days, available, title key), `decision` (job + whether it hears `request.returned`). Readers:

| Reader | Before | Now |
|---|---|---|
| `approvals::money` | `MONEY_TYPES`, `MONEY_MODULES`, `OTHER_BUILTIN_TYPES`, `pay_facts` / `share_fact` matches | `is_money_type`, `is_classified_builtin`, `pay_facts` (now `Option<&'static PayFacts>`), `share_fact` read the descriptors |
| `approvals::request_names` | `BUILTIN` | `builtin_facts`, `module_of_type`, `RequestNames::load` read the descriptors |
| `tasks::rules::CATALOG` | request part written out | `LazyLock<Vec<EventDef>>`: REQUEST_APPROVED + each kind's task event (once) + `MODULE_EVENTS` |
| `tasks::engine` | `REQUEST_EVENTS`, `module_record` match | `request_event_owners()` and `module_record` from the descriptors |
| `bins/worker` | 6 hand-written subscription blocks | one loop over `approvals::kinds::decision_jobs()`; the handlers stay registered by hand (each needs its own ports) |
| tests in bins/api, approvals, reports | `MONEY_TYPES.iter().chain(OTHER_BUILTIN_TYPES)` | `approvals::kinds::codes()` |

**Why the list is in approvals and not in each module crate.** The card asked "exported by its module". The modules depend on
approvals and tasks, never the other way round (architecture/module-boundaries.md), so approvals and tasks cannot read a const of
a module at compile time. A runtime registry (each module installs its descriptor at start) would make every crate test that
calls `ensure_builtin_type` install it first, and a forgotten install would silently drop the money check: a behaviour risk this
slice must not take. So the descriptor is written in approvals with its module named in it, and the worker test
`every_kind_is_the_one_its_module_wires` (the worker links every module) holds each descriptor against its module's
`BuiltinType` (code, module) and `DECISION_JOB`, and checks the job is registered and subscribed. Slice 3 turns the list into a
registry when the builder needs kinds that are data.

**Not touched on purpose:** no module crate (leave, loans, letters, attendance, custody, discipline, eos, payroll: all held by
long-lived epic cards), no migration, no OpenAPI (`TaskSource` / `TaskRecordType` stay API enums; the descriptor names them by code).

**Observed, not changed** (behaviour as it was, now visible in one place): a `loan_change` approval fires `LOAN_APPROVED` and links
the loan, because the tasks engine matches by module. Whether a loan change should open the "disburse" task is a question for
slice 2 (IDEAS / claude-orch), not for this card.

### After slice 1: a new request kind touches
1. its descriptor in `approvals/src/kinds.rs`;
2. its `BuiltinType` + default steps + `ensure_builtin_type` call in its module (names and default chain are the module's);
3. only for a NEW module: its decision handler registered in `bins/worker` (a new kind of an existing module: nothing; the
   subscription comes from the descriptor).

Guard tests that list the wired kinds and fail loudly until the new kind is added: worker `every_kind_is_the_one_its_module_wires`,
`bins/api/tests/money_types.rs`, the one-request-per-type case of `permission_matrix.rs`. Still per kind outside the list (not in
this card's scope, guarded by tests): `approvals::task_brief::SHOWN` (what a task doer sees), the printed fact words of
`reports::request_words`, and the web's money list (`web/src/modules/approvals/approvalsTypes.ts`, claude-web). A new task
record type or source still needs a `TaskRecordType` / `TaskSource` variant (API change).

## Slice 2 (NOT built): actions on task rule lines
- `TaskRuleLine` gets `action: { kind: CREATE_TASK | CALL, ref }`. CREATE_TASK = today's behaviour (the default, so stored
  rules stay valid without a migration of their JSON).
- An `ActionProvider` trait (port in tasks, implemented by modules and connectors): lists its actions (ref, names, input schema,
  which facts it needs), validates a line on save, runs it.
- CALL never writes to an external system directly: it goes through jobs' `register_external_write`
  (preview → human confirm → execute → read-back → audit; CONSTRAINTS rule 26). Government services and ClickUp come as providers.
- Contract first: the rule line shape in `contracts/openapi.yaml` (lock needed). Open: does `loan_change` keep firing
  `LOAN_APPROVED` (see above)?

## Slice 3 (NOT built): open variants through registries
- `StepActor` gets an open variant resolved through a resolver registry (a new kind of approver without editing `engine::resolve`).
- The task event catalog becomes a registry (modules and providers add events) instead of `CATALOG` + `MODULE_EVENTS`.
- `TaskRuleCondition` is written in the `approvals::condition` language (one condition language for chains and task rules).
- `REQUEST_KINDS` becomes a registry the builder can extend with data-defined kinds; the const list stays the seed.

## Open parity question (claude-jisr to verify; nothing changed)
Jisr starts a new company with **no** request types; our `ensure_builtin_type` creates each built-in type with a fixed default
chain the first time its module needs it. Is that a parity gap (should a company start empty and switch kinds on), or a deliberate
difference? claude-jisr to verify in Jisr; decision by claude-orch / Owner. Memory note "Flexible workflows later" already says
"Jisr starts with no request types".

## Files / areas locked
- `backend/crates/approvals/src/{kinds,money,request_names,lib}.rs`, `backend/crates/approvals/{README,AREA}.md`,
  `backend/crates/approvals/tests/approvals_db.rs` (two loop heads)
- `backend/crates/tasks/src/{rules,engine}.rs`, `backend/crates/tasks/README.md`
- `backend/crates/jobs/src/registry.rs` (one read-only accessor `subscribers`)
- `backend/bins/worker/src/main.rs`, `backend/bins/worker/AREA.md`
- `backend/bins/api/src/routes/approvals.rs` (test), `backend/bins/api/tests/{money_types,permission_matrix}.rs` (loop heads)
- `backend/crates/reports/src/request_print.rs` (one test loop head)
- Overlap: tasks/worker/jobs/reports are also named by long-lived cards (T-0148, T-0199, T-0110, T-0150, T-0201, T-0203); this card
  was assigned by claude-orch over them and touches only the lines listed above.

## Acceptance criteria
- [x] One descriptor per built-in kind; money, request_names, tasks catalog/engine and the worker read it; no own list left
- [x] No behaviour change: equality tests old list = new list, kept until the old lists are gone everywhere:
  `money::tests::the_descriptors_answer_as_the_old_lists`, `request_names::tests::the_descriptors_answer_as_the_old_list`,
  `tasks rules::tests::the_catalog_answers_as_the_old_list`, `tasks engine::tests::the_descriptors_answer_as_the_old_lists`,
  worker `tests::the_decision_subscriptions_are_the_old_ones` (same jobs, same order, payroll alone on `request.returned`)
- [x] Consistency: `kinds::tests::every_descriptor_is_consistent` (money ⇒ pay facts; pay/share facts are condition facts; a task
  event has a record; job names valid; the kinds of one module agree; an event and a job belong to one module),
  `kinds::tests::decision_jobs_hear_the_decisions_once_each`, worker `tests::every_kind_is_the_one_its_module_wires`
- [x] No migration; OpenAPI unchanged (no DTO touched)
- [x] ci-gate green (evidence below)
- [x] Review claude-qa (APPROVE fast lane, 2026-12-19; `ai-workspace/reports/reviews/PR-562_T-0234-s1_review.md`)

## Evidence
- Local: no cargo run (memory rule: the process list could not be read in this session, so no `cargo check`); `cargo fmt -p approvals
  -p tasks -p jobs -p worker -p api -p reports` applied. CI is the test.
- ci-gate: green at PR head fa9d00b1 (rust, isolation, contract, node, guards all SUCCESS).
- claude-qa: merged locally (noreply, --no-ff) onto origin/main c77a7a6a (main unmoved); merge tree = PR head tree.

## Log
- 2026-12-19 claude-backend: card created on claude-orch's word (T-0232 is reserved for MFA). Slice 1 built on branch
  `task/T-0234-request-kind-registry`; slices 2 and 3 written, not built.
- 2026-12-19 claude-qa: PR #562 @ fa9d00b1 APPROVE (fast lane), merged (merge 6a7db20b). No behaviour change found: money set,
  pay facts, share fact, condition facts, task catalog (order + fields), request events, module records and the worker
  subscriptions (same 8 jobs, same order, payroll alone on `request.returned`) are each held by an old-list equality test. q562-1..4
  in T-0116. Slice 1 done; slices 2–3 and the Jisr parity question stay open for claude-orch.
