# Security review — PR #567 (T-0236 slice 1: manager levels 1–5, AUTO_APPROVE / AUTO_REJECT steps)

- Reviewer: claude-security (independent; did not write it). Fast lane, one round.
- Head reviewed: `279fdc4e`. ci-gate green (rust 25m43s incl. 4 new DB tests, isolation, contract, e2e).
- Static review only (low memory: no cargo, no Docker).
- **Verdict: APPROVE.** Merged locally `--no-ff` onto `6aef629e` (main had moved by #566, web only, no conflict).

## What was checked

| Question | Result |
|---|---|
| Money approved without a person — AUTO_APPROVE actor | Refused on save / create-with-type / publish (`money::step_problems` now refuses `steps[i].actor`; same function used by `config.rs` and `designer.rs`). At run time `engine::system_may_decide` returns false for any approval on `is_money_type` → step goes to HR admin (`auto_held`). |
| … chains stored before this change | Cannot hold AUTO_* actors (new enum values); a chain saved around the rule is held at run time (DB test edits `approval_chains.steps` directly and sees `auto_held`). |
| … resubmit | `resubmit` uses the same `first_active` with `PathOf` from the request type → same guard. |
| … timeouts | Unchanged path; after a timeout `advance` → `first_active`, so later AUTO steps are guarded. |
| … company-defined types | `is_money_type` matches by code OR module of a money kind, so a company type under `loans`/`payroll`/`eos` is money. A company type with no module moves no money (no module acts on its approval); see s567-2. |
| Module checks run for automatic decisions | `system_may_decide` calls `check_decide` (all decide guards) with the real `entity_ref`, decision and `last_step`; a refusal holds the step for HR admin. Test with a refusing guard passes. |
| Audit | Each automatic decision writes a history row (APPROVE/REJECT, actor none, reason `auto_approved`/`auto_rejected`/`auto_held`); final status via the same `finish` + `after_approval` as a person's last decision; REQUEST_SUBMITTED audit row kept. |
| Manager-line walk | Unchanged query (`people::directory`): recursive CTE filtered on `tenant_id` at every hop, depth ≤ 10, `map_while` stops at the first manager without a user (no level shift). Level > line length → `no_actor` → HR admin or SKIP (last step never skipped). No cross-tenant path. |
| Rights to edit chains | No handler / permission change in the diff. |
| Data loss / build | No migration; ci-gate green. |

## Timeout issue (reports/issues/2026-12-19_2330_timeout-approval-skips-decide-guards.md)
Not made worse. The timeout's own approval still skips the guards (pre-existing), but any AUTO_APPROVE step after it
now runs the guards with the true `last_step`, so a path ending in an automatic step is guarded at the end.

## Backlog (T-0116)
s567-1..5, one line each.
