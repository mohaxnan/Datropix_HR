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
| `record_decision`; `trail::{mark, since}` | `src/lib.rs`, `src/trail.rs` | T-0223: the row of a decision job; what others committed while a transaction worked (read by the payroll lock) |
| `redact::{prepare, is_denied_key, REDACTED, CHANGED}` | `src/redact.rs` | changed fields only; credential deny-list on key segments |
| `list`, `AuditFilter`, `AuditEventView`, `AuditEventPage`, `AUDIT_READ`, `PERMISSIONS` | `src/query.rs` | static SQL with optional filters, keyset cursor `(occurred_at, id)`; `PERMISSIONS` = registry declaration (T-0094) |
| `actors::{of, of_removed}` | `src/actors.rs` | T-0206: who did an act to a record, for a separation rule (payroll); never shown |
| `history::{of_records, removed_since}` | `src/history.rs` | T-0278: the events of some records, and which records were removed since a time, for a page of the module that owns them. No permission check: the caller has checked its own right, names type and actions, and shows only fields it knows (payroll: the history of a run's entries). `removed_since` reads a part of the log by time: always pass the latest time before which nothing can have been removed |
| `AccessChangeLog` | `src/access_log.rs` | implements `access::ChangeLog` (T-0094): each role change → its audit row + a `security_alert.*` row; unit test keeps the codes equal to `access::AccessAction`. `record_denial` (T-0107): a refused change → one `security_alert.role_assignment.denied` row (`outcome`, `reason`, `attempts_in_window`), through the limiter |
| `pii::{record_with_pii, read_pii, PiiCipher, PiiChange, AuditPii, SealedPii, OpenedPii}` | `src/pii.rs` | T-0109: encrypted PII before/after through the `PiiCipher` port (implemented by `secrets::Keyring`; dependency inversion, `secrets` depends on `audit`). AAD row binding = event skeleton (action, entity type/id, actor user, request id — the last added after security review L2 of PR #247), because ids are DB-generated |
| `DenialLimiter` | `src/denial_limit.rs` | per (tenant, actor), 10-minute window: rows at the 1st/10th/100th… refusal with the count; in-process (restart forgets, per instance) |

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Runtime roles may only INSERT/SELECT audit rows (AC-A1) | `backend/crates/db/tests/platform_schema.rs` (T-0090) |
| 2 | The audit row commits or rolls back with the change (AC-A2) | `backend/crates/tenancy/tests/tenancy_db.rs::a_failed_audit_insert_rolls_the_mutation_back` |
| 3 | No credential/secret value is ever stored (AC-A3) | `src/redact.rs::tests::*`, `tests/audit_db.rs::record_stores_who_what_and_only_changed_non_secret_values` |
| 4 | The actor comes from the authenticated principal only (security N1) | `Actor::from_principal`; api `auth.rs` (principal only from a request extension) |
| 5 | Reads stay inside the tenant; the log itself needs `platform.audit.read`, the narrow reads (`actors`, `latest`, `history`) the right of the module that asks (`payroll/tests/entry_history_db.rs::only_who_reads_the_entries_reads_their_history`) | `tests/audit_db.rs::list_filters_paginates_and_stays_inside_the_tenant`, `…::reading_the_log_needs_the_permission` |
| 6 | Invalid events (non-object before/after, bad entity type) are refused before any write | `tests/audit_db.rs::an_invalid_event_is_refused_and_nothing_is_written` |
| 7 | A refused role change leaves a committed alert row; the change itself is not written (T-0107) | `tests/denied_role_changes.rs::every_kind_of_refusal_is_recorded_in_its_own_transaction`, `access/tests/access_db.rs` (reasons) |
| 8 | A flood of refusals costs at most 1 + log10(N) rows per actor and window | `src/denial_limit.rs::tests::*`, `tests/denied_role_changes.rs::a_flood_of_refusals_collapses_into_counted_rows` |
| 9 | PII values are stored only encrypted, never credentials, and do not open in another event / tenant; a crypto-shred leaves the skeleton (T-0109) | `secrets/tests/keyring_db.rs::audit_pii_values_are_stored_encrypted_and_bound_to_their_event`, `src/pii.rs::tests::*` |
| 10 | The trail shows what the same company committed since the mark, from the commit on (T-0223) | `tests/audit_db.rs::the_trail_shows_what_was_committed_meanwhile`, `payroll/tests/payroll_db.rs::a_change_saved_while_the_run_is_checked_is_not_missed` |

## 4. How to change safely
- New action: `const X: Action = Action::new("module.resource.verb")` (checked at compile time).
- New deny-listed credential word: add it to `DENIED_SEGMENTS` + a case in `credential_keys_are_denied_on_any_segment`.
- Not done yet (recorded in card T-0092): per-subject shred path (AC-A4,
  privacy center), hash chain (AC-A5, optional), pre-tenant security events (AC-A6, needs G1 / T-0098), client IP.

## 5. Guarding tests
`cargo test -p audit` (unit + `tests/audit_db.rs`, needs the local/CI Postgres of `db::testing`).
