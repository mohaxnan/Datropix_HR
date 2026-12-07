# SYSTEM OVERVIEW

> Status: APPROVED v1.0 (Owner 2026-12-07) (T-0018) · Author: claude-orch · Approval: Owner
> Binding inputs: CONSTRAINTS.md §4 (locked stack), ADR-0002 (RLS), ADR-0007 (quality first),
> ADR-0008 (Jisr connector), and the private connector ADRs (private repo)

---

## 1. The shape in one picture

```
                    ┌──────────────────────────── Users ────────────────────────────┐
                    │  Owner / HR / managers (web)        employees (mobile, Phase 5) │
                    └───────────────┬───────────────────────────────┬────────────────┘
                                    │ HTTPS (same public API)        │
                          ┌─────────▼─────────┐            ┌────────▼────────┐
                          │  web  (React/Vite) │            │ mobile (Expo)   │
                          │  static, CDN       │            │                 │
                          └─────────┬─────────┘            └────────┬────────┘
                                    └──────────────┬────────────────┘
                                                   │ REST + JSON  (contracts/openapi.yaml)
                ┌──────────────────────────────────▼───────────────────────────────────┐
                │  api  (Rust · Axum)   — MODULAR MONOLITH, one binary                  │
                │  auth → tenant context → permission check → module service → DB tx   │
                └───────┬──────────────────────┬──────────────────────┬────────────────┘
                        │ SQL (RLS enforced)    │ enqueue jobs          │ files
                ┌───────▼────────┐     ┌────────▼─────────┐    ┌───────▼──────────┐
                │ PostgreSQL     │◄────┤ worker (Rust)    │    │ Object storage   │
                │ RLS per tenant │     │ jobs, schedules, │    │ (S3, KSA region) │
                │ + job queue    │     │ sync, alerts,    │    │ documents, PDFs  │
                └────────────────┘     │ PDF (Typst)      │    └──────────────────┘
                                       └───┬──────────┬───┘
                               commands    │          │ HTTPS
                          ┌────────────────▼──┐   ┌───▼──────────────────────────────┐
                          │ browser-runner    │   │ external APIs: HR-system Open API,│
                          │ (Playwright, for  │   │ ClickUp, Google Drive, biometric  │
                          │  connector channels│  │ devices/export                    │
                          │  without an API)  │   └───────────────────────────────────┘
                          └───────────────────┘
        Secret store (KMS-encrypted): connector sessions, API keys, OAuth tokens — per tenant
```

## 2. Components

| Component | What it is | Why this way |
|-----------|-----------|--------------|
| **web** | React + Vite + TS, Tailwind, shadcn/ui, Motion; Arabic-first RTL | Locked stack. Static build on a CDN; talks only to the public API |
| **mobile** | Expo (Phase 5) | Same API + same permissions as web |
| **api** | One Rust/Axum binary, internally split into modules with hard boundaries (module-boundaries.md) | A modular monolith is simpler to run, test and change than microservices at our size, while module boundaries keep it splittable later |
| **worker** | Second Rust binary from the same workspace; runs background jobs and schedules | Sync, alerts, PDF generation, imports must never block a user request |
| **job queue** | Tables in PostgreSQL (`FOR UPDATE SKIP LOCKED`), not a new broker | No extra infrastructure; transactional enqueue (job is created in the same transaction as the data change). ADR-0010 (ACCEPTED) |
| **browser-runner** | Isolated service that drives a headless browser for connector channels defined in private ADRs (legal gate T-0003) | Browser automation is fragile and heavy; isolating it protects the API and lets it be restarted/scaled alone. Technology: Playwright TS sidecar, ADR-0011 (ACCEPTED) |
| **PostgreSQL** | Single database, shared schema, RLS on every tenant table (ADR-0002) | Locked stack; isolation enforced by the database, not by memory |
| **object storage** | S3-compatible bucket in a Saudi region; per-tenant key prefix; server-side encryption | Locked stack; documents never leave KSA |
| **secret store** | Managed secrets + KMS envelope encryption; per-tenant secrets (connector sessions, ClickUp token, Google OAuth) | A stored connector session = broad access to the customer's account — must be encrypted, auditable, revocable |

## 3. One request, end to end

1. Request arrives with a session token → **auth** resolves user + tenant.
2. API opens a DB transaction and sets `app.tenant_id` (transaction-local) → RLS now filters every query.
3. **permission check** (role → permission) happens in the module's service, before any data access.
4. Module service runs domain logic; writes data + **audit entry** + any **jobs** in the same transaction.
5. Commit. Response in the standard format with `request_id`. Worker picks up jobs.

## 4. Data provenance during side-by-side (the key design idea)

While Jisr is still the system of record, our database holds two kinds of data:

| Kind | Example | Rule |
|------|---------|------|
| **Mirrored** (Jisr owns it) | employee name, payroll lines, leave balance | Written ONLY through the owning module's ingest interface (`apply_mirrored`), called by the sync engine. Connectors never touch another module's tables (module-boundaries §Mirrored data). Every row carries `source = 'JISR'`, `external_id`, `synced_at`, `source_hash`. Users cannot edit it here; edits go to the source system (confirmed action flow) and come back by sync. |
| **Native** (we own it) | contracts, identity-document expiry, alerts, approval history, our calculations, ClickUp links | Written by our modules. Never overwritten by sync. |

**Cutover (Phase 6)** = flipping a module's ownership from `jisr` to `native` per tenant, through a
setting, after its comparison report matches. No schema rewrite. This is why provenance columns
exist from day one.

## 5. Environments

| Env | Purpose | Data |
|-----|---------|------|
| local | Developer machine (Docker Compose: Postgres + api + worker) | Synthetic seed data only |
| staging | Every merge to `main` deploys here automatically | Synthetic data + a test tenant |
| production | Real tenants (pilot first). Must exist BEFORE Phase 3 starts (T-0024), so native history starts accumulating early. | Real data; Saudi region only |

No real personal data ever goes to local or staging.

## 6. Cross-cutting standards
- **API:** contract-first OpenAPI; ADR-0005 rules (one pagination contract, stable English enums, net pay always present, webhooks).
- **Errors:** one JSON error format with `request_id`.
- **Logs:** structured JSON, `request_id` + `tenant_id` on every line, never personal data or secrets.
- **Time:** instants TIMESTAMPTZ UTC; civil dates DATE (+ original Hijri when the source is Hijri); shown Hijri + Gregorian in the tenant's timezone (Asia/Riyadh default).
- **Money:** integer halalas, currency code per tenant (SAR default).
- **i18n:** every user-facing string has `ar` and `en`; API returns codes, UI translates.

## 7. Decisions
- ACCEPTED: ADR-0002 (+A1), ADR-0004 (AWS KSA, Azure KSA fallback, synthetic-only staging in UAE), ADR-0010, ADR-0011.
- PROPOSED, decide before Phase 2: ADR-0013 field-level encryption.

## 8. Cutover semantics (from claude-qa review m9)
- Cutover is per tenant and per module. When ownership flips to NATIVE, sync for that module stops writing.
- Existing `source=JISR` rows stay as history: they become read-only, and `source` stays JISR.
- New rows are NATIVE.
- Mixed rows such as Employee are owned field by field. The ownership map lists which fields are native, for example `punch_exempt` and `work_location`. Sync never overwrites a native field.
