# ARCHITECTURE — the blueprint (Phase 0, must be approved before any code)

| File | Content | Task |
|------|---------|------|
| system-overview.md | Big picture: web, mobile, API, DB, jobs, connectors, storage; how they talk | T-0018 |
| module-boundaries.md | Every backend module, what it owns, its public interface, who may call it | T-0018 |
| repo-structure.md | Final folder tree for code, naming rules, where new things go | T-0018 |
| extensibility.md | Theme/design tokens, per-tenant settings, feature flags, connector adapters, i18n | T-0018 |
| domain-model.md | Entities and relations (tenant, legal entity, employee, contract, payroll…) | T-0019 |
| build-order.md | Dependency graph of modules → the only allowed build order | T-0020 |
| design-system.md | Look & feel: tokens, font, RTL, components, data display rules | T-0022 |

Related decisions: ADR-0002 (RLS), ADR-0005 (API rules), ADR-0008/0009 (connector), ADR-0010 (job queue), ADR-0011 (browser-runner).
Status: APPROVED v1.0 by the Owner 2026-12-07 after claude-qa review + re-check (reports/reviews/). Any change now needs an ADR.

Rules: diagrams as text (mermaid/ASCII) so agents can read them; every change after approval
needs an ADR. Written by claude-orch, reviewed by claude-qa (fresh eyes), approved by the Owner.
