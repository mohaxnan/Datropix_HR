# DECISIONS (ADR) INDEX

Every decision about WHY something is built a certain way lives here.
Check this index before proposing any structural change.

Statuses: PROPOSED (waiting for Owner) · ACCEPTED · SUPERSEDED by ADR-XXXX · REJECTED
Only ACCEPTED decisions bind agents. Template: templates/decision.md

| ADR | Title | Status | Date |
|-----|-------|--------|------|
| [ADR-0001](ADR-0001_multi-agent-workspace.md) | Multi-agent workspace & governance | ACCEPTED | 2026-12-07 |
| [ADR-0002](ADR-0002_tenant-isolation-rls.md) | Tenant isolation with PostgreSQL RLS | ACCEPTED (Amendment A2 ACCEPTED Owner 2026-12-12, T-0098) | 2026-12-07 |
| [ADR-0003](ADR-0003_repo-layout.md) | Monorepo layout & code location | ACCEPTED (visibility superseded by ADR-0015) | 2026-12-07 |
| [ADR-0005](ADR-0005_api-design-rules.md) | API design rules (lessons from Jisr) | ACCEPTED | 2026-12-07 |
| ADR-0006 | Coexistence strategy (private) | ACCEPTED | 2026-12-07 |
| [ADR-0007](ADR-0007_quality-first-planning-gate.md) | Quality first: blueprint before code, built to grow | ACCEPTED | 2026-12-07 |
| [ADR-0008](ADR-0008_jisr-connector-product.md) | Jisr connector is a product feature (self-service, Open API + Excel) | ACCEPTED (pt 3 superseded by private ADR-0009) | 2026-12-07 |
| ADR-0009 | Connector access channel (private) | ACCEPTED | 2026-12-07 |
| [ADR-0010](ADR-0010_postgres-job-queue.md) | Background jobs in PostgreSQL | ACCEPTED | 2026-12-07 |
| [ADR-0011](ADR-0011_browser-runner-technology.md) | Browser-runner technology (Rust vs Playwright) | ACCEPTED (Playwright sidecar) | 2026-12-07 |
| [ADR-0004](ADR-0004_cloud-provider.md) | Cloud provider (AWS vs Azure, Saudi region) | ACCEPTED (AWS KSA, fallback Azure KSA) | 2026-12-07 |

| ADR-0012 | Connector connect mechanism (private) | ACCEPTED | 2026-12-07 |
| [ADR-0013](ADR-0013_field-level-encryption.md) | Field-level encryption, tenant keys, blind index | ACCEPTED (Amendment A1 ACCEPTED Owner 2026-12-12, T-0098; G6 option C chosen) | 2026-12-07 |
| [ADR-0014](ADR-0014_area-ownership-and-change-safety.md) | Area ownership, AREA.md maps, owner sign-off, fresh session per task | ACCEPTED | 2026-12-07 |
| [ADR-0015](ADR-0015_public-repo-private-companion.md) | Public sanitized repo + private companion repo | ACCEPTED (Owner 2026-12-07; v1.6 wording approved 2026-12-08) | 2026-12-07 |
| [ADR-0016](ADR-0016_sso-design.md) | SSO design (Entra ID / Google), design only | ACCEPTED (Owner 2026-12-12, T-0097, PR #171) | 2026-12-11 |
| [ADR-0017](ADR-0017_identity-via-keycloak.md) | Identity via Keycloak (OIDC BFF, one realm + Organizations) | ACCEPTED (Owner via claude-orch 2026-12-10, with CONSTRAINTS §4 amendment D9 / O-K4; T-0100, PR #183) | 2026-12-10 |
| [ADR-0018](ADR-0018_pay-rule-formulas.md) | Pay rules the company edits: formulas as data, with legal limits | ACCEPTED (claude-orch, delegation 2026-12-11; T-0280) | 2026-12-29 |

Private ADRs (no link): text lives in the private companion repo — see ../PRIVATE-REPO.md.
