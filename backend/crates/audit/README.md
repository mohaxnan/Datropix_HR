# audit — layer 1: the append-only audit log

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: who changed what, when — `audit_events` (migration 0010). Card T-0092, spec platform-core §10,
T-0040 threat model D2.5.

Public interface:
- `record(tx, actor, meta, event)` — writes ONE event inside the caller's tenant transaction (commit together or
  roll back together). Stores only changed fields; credential/secret fields become `[REDACTED]` / `[CHANGED]`.
- `list(database, caller, filter, page)` — the audit log viewer: filters actor / entity / action / time range,
  newest first, cursor pagination; needs `platform.audit.read`.
- `Actor::from_principal` (the actor comes from authentication, never from request input), `Action`
  (`module.resource.verb`), `SECURITY_ALERT` category (`security_alert.*` actions until the alerts module exists).

- `record_decision(tx, action, entity, before, after)` (T-0223): the row of a worker job that applied a decided approval.
- `trail::mark(tx)` / `trail::since(tx, mark, except)` (T-0223): the audited changes that became visible in between, the caller's own rows
  included. The payroll lock uses it, so a change without its audit row is not seen there. A row written more than an hour before the
  reading transaction began and committed only now is not found.

- `pii::record_with_pii(tx, cipher, actor, meta, event, pii)` / `pii::read_pii(tx, cipher, event_id)` (T-0109) —
  PII before/after values in `before_pii_enc` / `after_pii_enc`, sealed by a `pii::PiiCipher` (the port; the
  `secrets` crate's `Keyring` implements it). Same rules as plain values (changed fields only, credentials
  masked), then encrypted; bound to tenant + column + key version + the event skeleton. `read_pii` answers
  `NotRecorded` / `Shredded` / `Values`; the caller checks the reveal permission.

Feature `openapi`: utoipa schemas for the read DTOs.

Must NOT go here: personal data in `before`/`after` (PII goes through `pii::record_with_pii`, ADR-0013), keys or
crypto (the `secrets` crate), UPDATE/DELETE of audit rows (the DB refuses them; the per-subject shred path is a
later privacy-center card).
