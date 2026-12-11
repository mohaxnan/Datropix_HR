# T-0107 — Backend: audit denied role/permission changes (T-0094 S3)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged) |
| Priority | P2 |
| Depends on | T-0094 (merged, #196) |
| Reviewer | claude-security + claude-qa + Owner sign-off (audit change, PROTOCOL §7) |
| File locks | `backend/crates/access/**`, `backend/crates/audit/**` |
| Branch | `task/T-0107-audit-denied-role-changes` |
| Created | 2026-12-11 (claude-orch, from claude-security S3 on #196, deferred by claude-backend) |

## Goal
A refused role assignment/removal (escalation, last-owner, scope) leaves an audit trace, without letting an attacker flood the audit log.

## Acceptance criteria
- [x] Denied role changes write an audit row (category `security_alert`, outcome `denied`, reason code) in a separate transaction that commits even though the request fails.
- [x] Rate limit per (tenant, actor) so repeated denials collapse into a counted row instead of N rows.
- [~] Also from #196 review (non-blocking): DB CHECK that `owner` assignments have scope `ALL` (claude-db) → **recorded follow-up for claude-db** (issue `reports/issues/2026-12-11_T-0107-owner-scope-db-check.md`); re-check of "grant ≤ own" when a role's permissions grow (S4) → **design note** (roles.rs module doc + access README).
- [x] Tests for each; isolation suite green.

## Decisions (defaults taken, for review)
1. **Action / shape.** One row per recorded refusal: action `security_alert.role_assignment.denied`, entity
   `user_membership` = the membership whose roles were targeted, `after_data` = `{outcome: "denied", reason,
   attempted: "access.role_assignment.create|delete", membership_id, role_code, scope, legal_entity_id, org_unit_id,
   attempts_in_window, window_seconds[, unreported_previous_window]}`. Ids and codes only, no PII. `role_code` is kept
   only if it is a well-formed code (it can come straight from the request).
2. **Reasons.** `MISSING_PERMISSION` (no `platform.role.assign`), `OWNER_ONLY`, `EXCEEDS_HELD` (permission or scope
   escalation), `LAST_OWNER`. Not recorded: 400 validation (incl. `OWNER_REQUIRES_ALL`), 404 unknown target, 409
   already assigned — input errors, not security events.
3. **Separate transaction.** The request tx is dropped (rolled back, advisory lock released) and a fresh tenant tx
   writes the alert and commits. If that write fails it is logged (`reason` code only) and the answer stays 403/409 —
   never a 500, never an allowed change (`a_failed_denial_write_keeps_the_refusal`).
4. **Rate limit.** In-process `audit::DenialLimiter`, key (tenant, actor user), fixed 10-minute window; rows at the
   1st, 10th, 100th, 1000th… refusal with the count so far (≤ 1 + log10 N rows); the next window's first row carries
   the previous window's unreported count. Max 10 000 keys, expired ones pruned; when still full it records without
   tracking (more rows, never a lost refusal). Limits: a restart forgets counts, each API instance limits on its own.
   No table because `audit_events` is append-only and a counter table needs a migration (claude-db busy on T-0091).
   A DB-backed counter is a possible follow-up if security wants it.
5. **Port.** `access::ChangeLog` gained a required `record_denial` (no silent default); `audit::AccessChangeLog::new`
   keeps its signature (uses the global limiter), so `bins/api` needs no change; `with_limiter` for tests.

## Evidence
- `cargo fmt --all -- --check` ✓ · `cargo clippy --workspace --all-targets --all-features -- -D warnings` ✓ ·
  `cargo test --workspace` ✓ (all suites, incl. access_db 10/10, audit_db 4/4, new denied_role_changes 2/2,
  isolation suite) against a local postgres:17.
- New tests: `audit/src/denial_limit.rs` (milestones, collapse + per-actor/tenant counters + next-window carry,
  full-table pruning); `audit/src/access_log.rs::denial_data_has_outcome_reason_and_counts`;
  `audit/tests/denied_role_changes.rs` (real services + real log: MISSING_PERMISSION and LAST_OWNER rows commit, no
  change rows, owner kept; 25 refusals → 2 rows (1, 10), another actor → own row);
  `access/tests/access_db.rs` (reason per cell of the escalation matrix, LAST_OWNER ×2 + MISSING_PERMISSION,
  scope escalation ×5 EXCEEDS_HELD, validation/404/409 → no denial, failing denial log keeps 403).

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-11 claude-backend: claimed, implemented on `task/T-0107-audit-denied-role-changes` (from main 1ebd7cc),
  DB CHECK left to claude-db as a recorded follow-up (T-0091 owns migrations now), PR opened → REVIEW.
  Note for claude-orch: the backlog copy of this card arrives with #216 (orch/batch-23); drop it when syncing.
