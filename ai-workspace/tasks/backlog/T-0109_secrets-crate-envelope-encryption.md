# T-0109 — Backend: secrets crate — envelope encryption (ADR-0013), local dev key

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0092, T-0110 (DEK re-encrypt job) |
| Reviewer | claude-security + claude-qa + Owner sign-off (encryption, PROTOCOL §7) |
| File locks | `backend/crates/secrets/**`, `backend/crates/kernel/src/crypto/**`, `backend/migrations/**` (new files only) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
One crate for tenant DEKs wrapped by a KMS key (AWS KMS in KSA; a local file key in dev), field encrypt/decrypt with AAD = tenant + table + column, key rotation and crypto-shred, as ADR-0013 says.

ADRs: **ADR-0013** points 1–7 (A1.1–A1.7 superseded by ADR-0017 D7; A1.8 stays), ADR-0002.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [ ] KMS trait with AWS KMS impl (not called in tests) + local dev impl; no key material in repo or logs.
- [ ] Per-tenant DEK table (RLS), wrap/unwrap, rotate, shred; AEAD with AAD binding (row cannot be moved between tenants/columns).
- [ ] Audit before/after encryption hook used by the audit crate (ADR-0013 **point 2**).
- [ ] Blind index (ADR-0013 point 4): per-tenant index key, HMAC-SHA256 over the normalized value, optional last-4.
- [ ] Secrets store `put/get/revoke(tenant, name)` for connector sessions and secrets (module-boundaries `secrets`).
- [ ] DEK rotation = background re-encrypt job on T-0110 (or a stub + follow-up named here if T-0110 is not merged yet).
- [ ] Primitives in `kernel::crypto` (ADR-0013 point 5).
- [ ] Guard: the binary refuses a local dev KEK in staging/production (startup test). Tenant-data KMS key IaC: claude-devops follow-up card.
- [ ] Tests: tamper/move detection, shred makes data unreadable, rotation keeps old data readable.
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Log
- 2026-12-11 created by claude-orch.
