# MODULE BOUNDARIES

> Status: APPROVED v1.0 (Owner 2026-12-07) (T-0018) · Author: claude-orch · Approval: Owner

Every backend module is a Rust crate with ONE public interface (`pub` service trait + DTOs).
Rules (enforced in review, and by `cargo` dependency direction):
1. A module calls another module ONLY through its public interface. Never its tables.
2. A module owns its tables; no other module reads or writes them directly.
3. Dependencies point DOWN the layers only (layer N may use layers < N). No cycles.
4. Cross-module reactions use **domain events** (outbox table → worker), not direct calls upward.

---

## Layers and modules

### Layer 0 — kernel (shared, no business logic)
| Crate | Owns |
|-------|------|
| `kernel` | IDs, money (halalas), dates (UTC instants, CivilDate, HijriDate + calendar_source), errors, pagination, i18n codes, `TenantContext`, `RequestContext`. Pure types and logic only — no I/O, no logging setup. The `Pii<T>` wrapper type lives here (runtime only implements its redaction in logs). NO ID type created by `typed_id!` (TenantId, UserId, …) implements `Default` |
| `runtime` | Process plumbing for binaries ONLY: logging/tracing setup + PII redaction layer, config loading, graceful shutdown. Product crates (platform, services, domain, experience, connectors) never depend on it. Allowed users: `bins/*`, and the infrastructure crate `db` for config reading and its `migrate` binary only (decisions 2026-12-07: claude-qa T-0008 review; claude-orch after the T-0009 review) |
| `db` | Connection pool, transaction-per-request with `app.tenant_id`, migrations runner, test DB harness |

### Layer 1 — platform (every tenant, every module needs these)
| Crate | Owns | Public interface (examples) |
|-------|------|------------------------------|
| `tenancy` | tenants, legal entities (commercial registrations), tenant settings, feature flags, plans | `current_settings()`, `is_enabled(flag)` |
| `identity` | users, credentials, sessions, MFA, SSO links | `authenticate()`, `current_user()` |
| `access` | roles, permissions, role assignments, data scopes (ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF) | `require(permission, scope)` |
| `audit` | append-only audit log | `record(actor, action, entity, before, after)` |
| `secrets` | per-tenant encrypted secrets | `put/get/revoke(tenant, name)` (no plaintext ever leaves this crate except to its caller in memory) |
| `jobs` | job queue, schedules, outbox, retries | `enqueue()`, `schedule()`, `publish(event)` |
| `files` | object storage, file metadata, virus scan hook | `store()`, `signed_url()` |

### Layer 2 — shared business services
| Crate | Owns |
|-------|------|
| `approvals` | request types, approval chains, steps, delegation, full approval history (Phase 2) |
| `alerts` | alert rules, alert instances, "Today" items, notification delivery (in-app, ClickUp) |
| `documents` | templates, Typst rendering, generated documents, signatures |
| `integrations` | connector framework: `IntegrationSource` trait, sync runs, cursors, provenance, contract checks, health/pause |
| `connector-jisr` / `connector-clickup` / `connector-gdrive` / `connector-biometric` | one adapter each, implementing `IntegrationSource` (+ `ActionTarget` for Jisr/ClickUp) |

### Layer 3 — HR domain
| Crate | Owns | Depends on (besides layers 0–2) |
|-------|------|----------------------------------|
| `people` | employees, identity documents + expiry, contracts, org units, positions, pay groups (assignment) | — |
| `time` | shifts, schedules, punches, attendance days, punch-exemption | `people` |
| `leave` | leave types, policies, balances, accrual, leave requests | `people`, `time` |
| `payroll` | pay components, payroll periods/runs, lines, net pay, payslips, absence deductions | `people`, `time`, `leave` |
| `loans` | loans, schedules, balances, installments → payroll | `people`, `payroll` |
| `eos` | end-of-service settlements, termination reasons | `people`, `payroll`, `leave`, `loans` |
| `custody` | asset types, assets, assignments, returns | `people` |
| `discipline` | violations, investigations, penalties, disputes | `people`, `payroll` |

### Layer 4 — experience (read-heavy, composes others)
| Crate | Owns |
|-------|------|
| `workspace` | "Today" board, Employee 360 view (composes people + integrations + alerts + ClickUp + Drive) |
| `comparison` | side-by-side reports: our calculation vs Jisr, per module (Phase 4) |
| `reports` | standard reports + Excel export |
| `platform-admin` | owner/platform console: tenants, plans (Phase 7) |

### Binaries
| Binary | Contains |
|--------|----------|
| `api` | HTTP layer (Axum routers per module), auth middleware, OpenAPI |
| `worker` | job handlers + schedules for all modules |

---

## Who may call whom (summary)

```
experience (4) ──► domain (3) ──► shared services (2) ──► platform (1) ──► kernel/db (0)
       └───────────────────────────► shared services / platform
domain modules call each other only along the arrows in the table above (no cycles)
```

## Ownership by agent
| Agent | Crates |
|-------|--------|
| claude-backend | kernel, db, tenancy, identity, access, audit, secrets, jobs, files, approvals, alerts, documents, domain crates, workspace, comparison, reports |
| claude-connectors | integrations, connector-* |
| claude-web | web/** |
| claude-mobile | mobile/** |
| claude-devops | infra/**, CI |
| claude-qa | tests/e2e/**, isolation suite, reviews |
When the domain layer grows, split claude-backend into per-domain specialists (e.g. claude-payroll)
with their own notebooks — boundaries above make that split clean.

## Mirrored data: who writes it (from claude-qa review M1)
- Connectors (layer 2) map external data to **canonical DTOs** (`MirrorRecord<T>`, carrying the provenance fields) and nothing more. They never write another module's tables.
- Every module that holds mirrored data (people, approvals, leave, payroll, loans, discipline, custody) exposes `apply_mirrored(MirrorRecord<T>)` and `mark_removed(external_id)` through a trait defined in `integrations`.
- The worker binary (the composition root) wires the connector output to those traits. Dependencies keep pointing down. The owning module validates, writes, and emits its own events through the outbox.
- `source` values are UPPER_SNAKE: `NATIVE`, `JISR`, `CLICKUP`, `GDRIVE`, `BIOMETRIC`.
