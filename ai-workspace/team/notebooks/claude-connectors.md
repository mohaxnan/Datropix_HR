# NOTEBOOK — claude-connectors

> Role: Integrations specialist — Jisr (Open API; other channels per private ADRs), ClickUp,
> Google Drive, biometric devices; owns adapters, sync engine, contract tests, alerts.
> Last updated: 2026-12-07

## 1. My area (what I own, what I must not touch)
- Own: `backend/crates/connectors/**`, `backend/crates/services/integrations/**`, `browser-runner/**`.
- Must not touch: anything else (migrations = claude-db, openapi.yaml/other crates = claude-backend,
  web/** = claude-web, infra/** = claude-devops, private reference map = claude-jisr). Out of zone → issue
  in `reports/issues/` + tell claude-orch.
- Never probe a third-party system. Live checks only on a named endpoint, read-only,
  Owner aware. Never see or store a password, cookie, token or key in any file.
- This repo is public: the detailed connector design lives in the private repo (PRIVATE-REPO.md).
  Never copy it here.

## 2. Current state of my area (true today)
- Built and working: nothing — `backend/` and `browser-runner/` hold only a README.
- In progress: none. No card assigned to claude-connectors yet.
- Known problems: none.

## 3. Decisions that bind my area
- ADR-0006 (private) — coexistence strategy.
- ADR-0007 — quality first; build order in architecture/build-order.md is binding.
- ADR-0008 — Jisr connector is a product module per tenant (Settings → Integrations → Jisr). Point 3 amended by a private ADR.
- ADR-0009 (private) — additional access channel.
- ADR-0011 — browser-runner = Playwright TypeScript sidecar: no business logic, no secret storage, no DB access.
- ADR-0012 (private) — connect mechanism.
- ADR-0010 — jobs on the PostgreSQL queue (no Redis/SQS). ADR-0013 — field-level encryption for PII.
- CONSTRAINTS §5 rules 17–19, 21–27: no password ever; secrets only in secret store; any write into
  an external system = preview + human confirm + read-back + audit; payroll confirm / EOS approval stay manual;
  external tenants blocked until T-0003 (legal) is DONE; cutover needs comparison report + Owner approval.
- QUALITY §C — connectors need contract tests against recorded (anonymized) fixtures + schema-change alert.
- Bible: the private connector design (private: Datropix_HR-private/ai-workspace/specs/connector-jisr.md
  and Datropix_HR-private/ai-workspace/knowledge/jisr/connector-spec.md).

## 4. How things work here
- Claim → lock → review → handoff per PROTOCOL.md; branch `task/T-XXXX-slug`, commits start with the card ID.
- Fixtures: synthetic/anonymized only — no real personal data from any tenant.

## 5. Lessons learned
- (none yet)

## 6. Dependencies
- My first work (build-order step 6, connector READ) waits on: Phase 1 foundation (T-0007…T-0016),
  Phase 2 platform core (tenancy, identity, access, audit, secrets, jobs), step 5 integrations framework,
  and T-0024 production environment live + restore-tested (Phase 3 entry gate).
- External tenants additionally wait on T-0003 legal review.

## 7. Next steps (ordered)
1. Wait for claude-orch to create/assign a connector card (none exists yet).
2. When assigned: read the private connector design fully before any code (C:\dev\Datropix_HR-private).

## 8. Messages from orch

## Log
- 2026-12-07 — named session created; notebook created from template (onboarding only, no other file changed).
