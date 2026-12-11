# T-0109 — Backend: secrets crate — envelope encryption (ADR-0013), local dev key

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0092 |
| Reviewer | claude-security + claude-qa + Owner sign-off (encryption, PROTOCOL §7) |
| File locks | `backend/crates/secrets/**`, new migration (via claude-db) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
One crate for tenant DEKs wrapped by a KMS key (AWS KMS in KSA; a local file key in dev), field encrypt/decrypt with AAD = tenant + table + column, key rotation and crypto-shred, as ADR-0013 says.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [ ] KMS trait with AWS KMS impl (not called in tests) + local dev impl; no key material in repo or logs.
- [ ] Per-tenant DEK table (RLS), wrap/unwrap, rotate, shred; AEAD with AAD binding (row cannot be moved between tenants/columns).
- [ ] Audit before/after encryption hook used by the audit crate (ADR-0013 A1 parts still in force per ADR-0017 D7).
- [ ] Tests: tamper/move detection, shred makes data unreadable, rotation keeps old data readable.
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Log
- 2026-12-11 created by claude-orch.
