# AREA — backend/crates/approvals (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (+ claude-security for RLS / permissions) · bible: spec
`approvals-engine.md` v1.0, `approvals-engine-design-delta.md`, ADR-0010 (outbox, jobs), ADR-0002, module-boundaries.md
(layer 2). Migration 0015. Human intro: [README.md](README.md).

## 1. Purpose
Request types, approval chains (priority + safe conditions + ordered steps), decisions, delegations, timeouts and the
append-only approval history; effects leave through the outbox.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `Approvals` (database + `OrgDirectory` + `Clock`), `PERMISSIONS`, event types, `STEP_TIMEOUT` | `src/lib.rs` | every request/delegation service first requires `approvals.type.read` at any scope (module gate) |
| `Condition`, `Facts`, `validate_facts` | `src/condition.rs` | closed enum parsed from JSON; depth ≤ 4, ≤ 50 leaves; missing fact / type mismatch → false |
| `StepSpec`, `StepActor`, `OnTimeout`, `select_chain`, `validate_steps` | `src/chain.rs` | highest-priority active matching chain; no condition = fallback |
| `config::{list_types, create_type, update_type, list_chains, create_chain, update_chain}` | `src/config.rs` | `approvals.type.manage`; audited before/after; chain edit = `version + 1` |
| `requests::{submit, decide, cancel, resubmit, get, list_mine, inbox, history_by_actor}` | `src/requests.rs` | row lock per transition; history + audit in the same tx |
| `delegations::{create, list_mine, revoke}` | `src/delegations.rs` | Saudi civil-date window; shares authority; audited |
| `timeout::{StepTimeoutHandler, handle}` | `src/timeout.rs` | registered in `bins/worker` |
| `OrgDirectory`, `MembershipDirectory` | `src/org.rs` | port to the people module |

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Chain = highest-priority active chain whose condition matches; no match and no fallback → 422 `NO_MATCHING_CHAIN` | `chain::tests::selection_priority_conditions_inactive_and_fallback`, `tests/approvals_db.rs::chain_selection_by_priority_condition_and_fallback` |
| 2 | Conditions are data, never code; invalid ones are refused on save with a JSON path | `condition::tests::*` |
| 3 | Requester and subject never decide their own request; a missing / self actor goes to HR_ADMIN (else OWNER) with an ESCALATE row | `tests/approvals_db.rs::self_approval_is_impossible_and_a_missing_actor_falls_back_to_hr_admin` |
| 4 | Running requests use the steps snapshot taken at submit | `approval_requests.steps` (copied in `submit` / `resubmit`) |
| 5 | RETURNED → resubmit starts a new round; history of every round stays | `…::returned_request_resubmits_into_a_new_round_and_keeps_history` |
| 6 | A delegation counts only inside its date window; history records `on_behalf_of` | `…::delegation_honours_its_date_window_and_records_on_behalf_of` |
| 7 | Timeouts act only on the activation they were made for (idempotent) | `…::timeouts_skip_escalate_and_delegate_on_the_fake_clock` |
| 8 | `request.approved` / `.rejected` / `.cancelled` are published in the deciding transaction | `…::approve_through_every_step_emits_request_approved_in_the_outbox` |
| 9 | History is append-only; a terminal status never changes (DB) | `…::history_is_append_only_and_a_terminal_status_never_changes` |
| 10 | Tenant isolation of the 5 tables | `backend/crates/db/tests/isolation.rs`, `tests/isolation` (registry + FK probes) |
| 11 | Role × endpoint matrix | `bins/api/tests/permission_matrix.rs` |

## 4. How to change X safely
**Add an operator or a fact type.** Extend the enum in `condition.rs` + its parser + a table test; never add string
expressions. **Add an actor kind.** Extend `StepActor`, `validate_steps`, `engine::resolve`. **Plug in the people
module.** Implement `OrgDirectory` there and inject it in `bins/api/src/routes/approvals.rs::engine` and
`bins/worker/src/main.rs::registry`; add the `subject_ref` FK in the people migration.

## 5. Guarding tests
`cargo test -p approvals` (unit + `tests/approvals_db.rs`, real PostgreSQL via `TEST_DATABASE_ADMIN_URL`), the api
permission matrix, the db crate catalog/isolation suites and `tests/isolation`.

## 6. Dependents / known limits
- `bins/api` (`/v1/approvals/*`), `bins/worker` (timeout job). Owning modules subscribe to the events.
- Limits (later cards): Jisr mirror (read-only `source = JISR`), SLA alerts / "Today" items, working-day SLAs,
  company-defined form payload, bulk approve, per-company `delegation_allowed` setting, inbox does not filter role
  pools by scope (decide does).
