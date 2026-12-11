# T-0113 — Backend: request & approval engine (deliverable 9)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW (whole feature, one PR — stacked on #265 / T-0117 people) |
| Priority | P1 |
| Depends on | T-0094, T-0110 |
| Reviewer | claude-qa (fast lane, PROTOCOL §7) + claude-security for RLS/permissions; area sign-offs: claude-db (migration 0016 + db test registry), claude-qa (tests/isolation), claude-devops (restore-drill seed); Owner sign-off batched |
| File locks | `backend/crates/approvals/**`, `backend/migrations/0016_approvals_engine.sql`, `backend/bins/api/src/routes/approvals.rs` + route/registry/tag lines, `backend/bins/worker/src/main.rs` registry, `contracts/openapi.yaml` (approvals block only) + generated client, registries (`backend/crates/db/tests/common`, `tests/isolation`, restore-drill seed, `bins/api/tests/permission_matrix.rs`) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |
| Started | 2026-12-11 (claude-backend) |

## Goal
PHASE2 deliverable 9: request types (built-in + company-defined), approval chains with conditions and priority, ordered steps (named person or role, e.g. direct manager L1/L2), auto-skip / delegation after N days, post-approval actions, full queryable history.

**Primary source: `specs/approvals-engine.md` (APPROVED v1.0, Owner 2026-12-07).** Build as a Postgres state machine (T-0101: no Camunda/Temporal). The design note covers only the **delta** to the spec (chain snapshot at submit, delegation model).

ADRs: ADR-0010 (outbox, scheduled jobs), ADR-0002.

## Acceptance criteria
- [x] Design note = delta to the spec — `ai-workspace/specs/approvals-engine-design-delta.md`. **Deviation (Owner direction 2026-12-11 via claude-orch):** built in the same PR, reviewed together with the code (not "before code").
- [x] Spec §12 tests (`backend/crates/approvals/tests/approvals_db.rs`, real PostgreSQL): chain selection priority / conditions / fallback / no match (`chain_selection_by_priority_condition_and_fallback` + unit `chain::tests`); timeouts AUTO_SKIP / ESCALATE (manager → next manager → HR_ADMIN → OWNER → unchanged) / DELEGATE with `FakeClock`, not-due and stale activation ignored (`timeouts_skip_escalate_and_delegate_on_the_fake_clock`); history per request + per actor with paging (`history_per_actor_cancel_and_permissions`); self-approval impossible + missing actor → HR_ADMIN (else OWNER) (`self_approval_is_impossible_and_a_missing_actor_falls_back_to_hr_admin`); RETURNED → resubmit keeps history, new round (`returned_request_resubmits_into_a_new_round_and_keeps_history`); delegation date window + on_behalf_of (`delegation_honours_its_date_window_and_records_on_behalf_of`); `request.approved` in `outbox_events` written by the deciding tx (`approve_through_every_step_emits_request_approved_in_the_outbox`); safe condition language: closed enum, no eval (`condition::tests`, 6 tests).
- [x] Scope stated (delta D1): Jisr read-only mirror (§6/§8) and SLA alerts (§9) are OUT (later cards); also out: working-day SLAs, company-defined form payload, bulk approve, `delegation_allowed` setting.
- [x] Schema with RLS (5 tenant tables, FORCE RLS, composite FKs); append-only history (INSERT + SELECT grants only — test `history_is_append_only_and_a_terminal_status_never_changes`); state-machine trigger; chain steps snapshot copied into the request at submit/resubmit.
- [x] Timeouts via the jobs crate (`approvals.step.timeout`, enqueued with `run_at` in the activating tx, registered in `bins/worker`); post-approval actions as outbox events `request.approved` / `request.rejected` / `request.cancelled`.
- [x] Permission + scope checks via `access` (8 permission codes, module gate `approvals.type.read`, role-pool scope check on decide); every config change, decision, cancel, resubmit and delegation create/revoke audited (`audit::record` in the same tx).
- [x] Isolation suite green (5 tables + 8 FK probes registered); docs: crate README + AREA.md, migrations/AREA.md, worker AREA.md.

## Decisions (defaults taken, see delta D15)
SLA = calendar days · no matching chain → 422 `NO_MATCHING_CHAIN` · last step AUTO_SKIP approves · two consecutive identical actors = two clicks · delegation shares authority · DIRECT_MANAGER level 1–3 · steps stored as jsonb (no step tables) · `subject_ref` resolved through the `OrgDirectory` port (`MembershipDirectory` until people implements it) · same runtime grants for app_user and app_worker · `occurred_at DEFAULT clock_timestamp()` (keeps order of rows written in one tx — found by the test run).

## Evidence (2026-12-11, merged tree incl. #265 people, Postgres 17.6 on 127.0.0.1:55513)
- `cargo fmt --all --check` OK (backend + tests/isolation).
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → Finished, 0 warnings.
- `cargo test --workspace --no-fail-fast -- --test-threads=3` → 408 passed, 0 failed (approvals: 12 unit + 8 DB; api permission matrix incl. 18 approvals operations × 5 roles + 4 refused callers).
- `cargo test --manifest-path tests/isolation/Cargo.toml` → 38 passed, 0 failed (coverage, sql_layer incl. new FK probes, static scan).
- `contracts/tools`: `check` → "lint clean, server matches contracts/openapi.yaml, client up to date"; `npm run test` 21/21.
- NOT run locally: `npm run typecheck` (needs root `npm ci`; CI runs it), the restore drill script (seed SQL written, devops sign-off).

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-11 claude-backend: claimed; design delta written; Owner direction (via orch) → whole feature in one PR; built migration + crate + API + worker job + registries; one full test run → 2 fixes (matrix duplicate row, history order `clock_timestamp()`); renumbered 0015 → 0016 and merged `task/T-0117-people-core` (orch: people merges first); green again. → REVIEW, PR stacked on #265.
