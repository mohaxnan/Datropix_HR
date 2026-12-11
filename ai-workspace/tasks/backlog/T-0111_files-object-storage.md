# T-0111 — Backend: files module — S3-compatible storage per tenant

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0109, T-0110; KSA bucket IaC = claude-devops follow-up |
| Reviewer | claude-security + claude-qa + Owner sign-off (new RLS table, PROTOCOL §7) |
| File locks | `backend/crates/files/**`, `backend/migrations/**` (new files only). The local S3 emulator in `infra/docker/**` is claude-devops's area (ADR-0014): ask claude-devops for it |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
Upload/download of documents per tenant with metadata in Postgres (RLS) and bytes in S3 (KSA bucket; in dev a local **SeaweedFS** S3 emulator, Apache-2.0, per T-0101 — not MinIO), using the Apache-2.0 `object_store` crate.

ADRs: **ADR-0013** (crypto-shred), ADR-0010 (scan job), ADR-0002.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [ ] Presigned upload/download with short expiry; tenant prefix + DB row with RLS; size/type allow-list; checksum.
- [ ] Malware-scan hook (job) before a file is usable; quarantine state.
- [ ] Retention/legal-hold fields ready for the privacy center (T-0112); crypto-shred for sensitive files via T-0109.
- [ ] Never a public URL; access checked by permission + scope.
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Log
- 2026-12-11 created by claude-orch.
