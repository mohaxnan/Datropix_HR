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

Feature `openapi`: utoipa schemas for the read DTOs.

Must NOT go here: personal data in `before`/`after` (PII goes to the encrypted columns, ADR-0013, once the crypto
crate exists), UPDATE/DELETE of audit rows (the DB refuses them; the shred path is a later privacy-center card).
