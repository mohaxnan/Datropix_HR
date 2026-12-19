# Review — PR #562 (T-0234 slice 1: one descriptor per request kind)

- Reviewer: claude-qa (did not write it; author claude-backend) · 2026-12-19 · fast lane (PROTOCOL §7)
- Head: fa9d00b1 on base c77a7a6a (= origin/main at merge time) · ci-gate green (rust, isolation, contract, node, guards)
- Verdict: **APPROVE** — merged locally `--no-ff` with the noreply identity (merge 6a7db20b; tree = PR head tree)
- Not run locally: no cargo / Docker (low memory rule); CI is the build and test proof.

## What was checked (diff read in full: approvals kinds/money/request_names, tasks rules/engine, worker, jobs registry, tests)

| Promise | Finding |
|---|---|
| Money types never auto-approved | `is_money_type` now = any kind with `money` whose code OR module matches: same set (payroll_run, loan, loan_change, eos_settlement; modules payroll/loans/eos). `money::tests::the_descriptors_answer_as_the_old_lists` checks every old code + `company_x`/`req_0001` × every module + None against the old lists. Step-rule code (`NOT_ALLOWED_FOR_MONEY`, timeout ESCALATE) untouched. |
| Same pay facts (rights) | Same permission, company-wide flag and keys for all 5 kinds; equality test compares each field; `the_rights_of_pay_facts_exist` still holds them against the registry. `share_fact` only for `loan`, checked. |
| Same condition facts | `request_names::tests::the_descriptors_answer_as_the_old_list`: same length, same module and facts per code. `module_of_type` / `RequestNames::load` read the same data. |
| Decision jobs | One loop over `decision_jobs()` after all `register_job` calls; worker test `the_decision_subscriptions_are_the_old_ones` asserts the exact subscriber list and order on approved/rejected/cancelled (8 module jobs then `tasks` APPLY_JOB) and payroll alone on `request.returned`. `every_kind_is_the_one_its_module_wires` holds each descriptor's code/module/job against the module's own `BuiltinType` and `DECISION_JOB`. An unregistered job stops the worker at start (fail fast). |
| Task catalog / events / records | `the_catalog_answers_as_the_old_list` compares the full 13-entry catalog in order; engine `the_descriptors_answer_as_the_old_lists` covers `request_events`, `module_of_event`, `module_record` for every module + None. |
| OpenAPI / migration | No file under `contracts/` or `migrations/` in the diff; contract job green. `TaskSource`/`TaskRecordType` unchanged. |
| Card records slices 2–3 + Jisr question | Yes: slice 2 (actions via `register_external_write`), slice 3 (open `StepActor`, catalog/kinds registries), open parity question on `ensure_builtin_type` vs Jisr's empty start. |

No cross-tenant path, no rights change, no money change, no data loss. Nothing blocks.

## Maintainability
Before: ~7 hand places per new kind (module, money lists, request_names, worker subscription block, tasks CATALOG, REQUEST_EVENTS + module_record, model enums).
After: **3** — the descriptor in `approvals/src/kinds.rs`, the module's `BuiltinType` + `ensure_builtin_type`, and (new module only) the
handler registration in the worker. Guard tests fail loudly when a kind is half-added. Still per-kind outside the list (guarded by tests):
`task_brief::SHOWN`, report fact words, web money list; a new task source/record type is still an API enum. Clearly fewer places.

## Hardening (T-0116, one line each)
- q562-1 `tasks::rules::CATALOG` (LazyLock) skips a kind's task event with only a `tracing::error!` when its source/record code is unknown; the catalog test catches it, but a hard panic at first use would be louder.
- q562-2 The worker test lists the 11 wired kinds by hand (`[(BuiltinType, JobKind); 11]`): a new kind still edits that test; acceptable as a guard, drop when slice 3 makes modules register their own descriptor.
- q562-3 The web's money list (`web/src/modules/approvals/approvalsTypes.ts`) is a second copy of `money`; expose it from the server (or a generated constant) so the web cannot drift.
- q562-4 Not checked by the reviewer: nothing compiled or run locally (low memory); proof = ci-gate green at fa9d00b1 with main unmoved + main CI after the push.
