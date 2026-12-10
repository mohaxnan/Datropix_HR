# AREA — backend/crates/audit (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-security** (+ claude-qa) · bible: specs/platform-core.md §10,
T-0040 threat model D2.5 (AC-A1–A7), ADR-0013 (PII in audit), migration 0010.
Human intro: [README.md](README.md).

## 1. Purpose
Write and read the append-only audit log of one tenant.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `record`, `Actor`, `RequestMeta`, `AuditEvent`, `Action`, `SECURITY_ALERT` | `src/lib.rs` | in the caller's `TenantTx`; error → caller must not commit |
| `redact::{prepare, is_denied_key, REDACTED, CHANGED}` | `src/redact.rs` | changed fields only; credential deny-list on key segments |
| `list`, `AuditFilter`, `AuditEventView`, `AuditEventPage`, `AUDIT_READ`, `PERMISSIONS` | `src/query.rs` | static SQL with optional filters, keyset cursor `(occurred_at, id)`; `PERMISSIONS` = registry declaration (T-0094) |
| `AccessChangeLog` | `src/access_log.rs` | implements `access::ChangeLog` (T-0094): each role change → its audit row + a `security_alert.*` row; unit test keeps the codes equal to `access::AccessAction` |

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Runtime roles may only INSERT/SELECT audit rows (AC-A1) | `backend/crates/db/tests/platform_schema.rs` (T-0090) |
| 2 | The audit row commits or rolls back with the change (AC-A2) | `backend/crates/tenancy/tests/tenancy_db.rs::a_failed_audit_insert_rolls_the_mutation_back` |
| 3 | No credential/secret value is ever stored (AC-A3) | `src/redact.rs::tests::*`, `tests/audit_db.rs::record_stores_who_what_and_only_changed_non_secret_values` |
| 4 | The actor comes from the authenticated principal only (security N1) | `Actor::from_principal`; api `auth.rs` (principal only from a request extension) |
| 5 | Reads stay inside the tenant and need `platform.audit.read` | `tests/audit_db.rs::list_filters_paginates_and_stays_inside_the_tenant`, `…::reading_the_log_needs_the_permission` |
| 6 | Invalid events (non-object before/after, bad entity type) are refused before any write | `tests/audit_db.rs::an_invalid_event_is_refused_and_nothing_is_written` |

## 4. How to change safely
- New action: `const X: Action = Action::new("module.resource.verb")` (checked at compile time).
- New deny-listed credential word: add it to `DENIED_SEGMENTS` + a case in `credential_keys_are_denied_on_any_segment`.
- Not done yet (recorded in card T-0092): PII ciphertext columns (needs the crypto crate), shred path (AC-A4,
  privacy center), hash chain (AC-A5, optional), pre-tenant security events (AC-A6, needs G1 / T-0098), client IP.

## 5. Guarding tests
`cargo test -p audit` (unit + `tests/audit_db.rs`, needs the local/CI Postgres of `db::testing`).
