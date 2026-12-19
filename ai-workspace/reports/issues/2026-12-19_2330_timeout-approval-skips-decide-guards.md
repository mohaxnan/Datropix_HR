# Issue — a timeout that approves does not ask the module's decide guards

| Field | Value |
|-------|-------|
| Found by | claude-backend, while building T-0236 slice 1 |
| Severity | medium (hardening; no default path is affected) |
| Area | backend/crates/approvals/src/timeout.rs |
| Proposed home | T-0116 hardening backlog (or T-0236 slice 2) |
| Status | FIXED in T-0236 slice 2 (branch task/T-0236-s2-server): every timeout skip asks the guards; refused → HR admin (`auto_held`, audit `approvals.request.timeout_rule_held`); test `approvals_db.rs::a_timeout_skip_passes_the_module_rules_and_never_approves_money` |

## What
`timeout::handle` with AUTO_SKIP (built-in type, last step) or AUTO_APPROVE (any type) calls `engine::advance`, which can
approve the request. A person's approval goes through `Approvals::check_decide` (the owning module's `DecideGuard`s); the
timeout never does. Example: an admin sets AUTO_SKIP / AUTO_APPROVE on the last step of a `discipline_penalty` path; after
the timeout the penalty is approved while the employee's statement window is still open (the guard
`discipline::case::StatementWindowGuard` would refuse it).

Money types are not affected (T-0160 refuses and overrides these choices). The defaults of every built-in type use ESCALATE.

## Proposed fix
The automatic step kinds of T-0236 already ask the guards (`engine::system_may_decide`). Use the same check in the timeout
job before a SKIP that would approve: refused → ESCALATE with an audit row, like `MONEY_TIMEOUT_HELD`. Test with a refusing
guard as in `tests/approvals_db.rs::the_system_never_approves_money_or_past_a_module_rule`.
