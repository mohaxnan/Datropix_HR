# EXTENSIBILITY — how the system stays easy to change

> Status: APPROVED v1.0 (Owner 2026-12-07) (T-0018) · Owner requirement (ADR-0007): "later I change the look, add,
> adjust anything — and sell to other companies — without rebuilding."

| Need | Mechanism | Where |
|------|-----------|-------|
| Change product name, logo, colors, fonts, radius, density | **Design tokens** (one source) → CSS variables (web) + TS constants (mobile). Product name + logo from config. Per-tenant branding later = token overrides per tenant. | `packages/design-tokens`, `tenancy` settings |
| Light/dark, new themes | Themes = token sets; components never hard-code values | same |
| Company-specific behavior (work week, leave policy, approval chain, payroll components, alert thresholds) | **Tenant settings** with typed schema + defaults; editable in Settings UI; audited | `tenancy` |
| Turn features on/off per company or per plan | **Feature flags** (tenant + plan level) checked in API and UI | `tenancy` |
| New request types (e.g. "custody return") | Data, not code: request type definitions + form schema + chain rules | `approvals` |
| New alert types | Alert rule registry: each module registers rules; thresholds are settings | `alerts` |
| New documents/letters | Typst templates stored per tenant with variables from a documented data model | `documents` |
| New external system | Implement `IntegrationSource` (read) and optionally `ActionTarget` (write) in a new connector crate | `integrations` |
| Switch a module's source from an external system to native, module by module | Provenance + per-tenant ownership setting (system-overview §4) | `integrations`, domain modules |
| New language | Add `xx.json` in `packages/i18n`; API already returns codes | `packages/i18n` |
| New client (mobile, partner, AI assistant) | Same public, documented API (ADR-0005) and same permission checks | `contracts/openapi.yaml` |
| Selling to company #2 | Already multi-tenant (RLS); onboarding = create tenant + settings + connector setup | `platform-admin` (Phase 7) |
| Splitting a module into its own service later | Module boundaries + events already isolate it | module-boundaries.md |

## Anti-patterns (rejected in review)
- `if tenant_id == <PILOT>` or any company name in code.
- Hard-coded colors, font sizes, Arabic/English strings in components.
- A module reading another module's tables.
- A connector's data shape leaking into domain modules (map at the connector boundary).

## Tenant-editable templates (from claude-qa review m7)
Typst templates edited by tenants render in a sandboxed Typst world:
- no filesystem or package access, only the provided variables and fonts;
- time and memory limits;
- output size cap.
