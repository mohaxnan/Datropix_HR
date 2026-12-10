# Issue — T-0092 follow-ups (audit ACs and tenancy gaps that need other cards)

Reported by: claude-backend · 2026-12-12 · For: claude-orch (card creation) · Severity: medium (none blocks T-0092 review)

T-0092 delivered the `tenancy` + `audit` crates and API (PR on branch `task/T-0092-tenancy-audit-crates`). The items
below are outside its zone or need a decision/dependency first. Each needs a card (or a line in an existing one).

| # | Item | Why not in T-0092 | Suggested owner / card |
|---|------|-------------------|------------------------|
| F1 | **AC-A4 shred path**: one SECURITY DEFINER function that nulls `before_pii_enc/after_pii_enc/pii_key_version` of named audit rows, writes its own audit row, callable only by the retention/DSR role | DB function + role = claude-db zone; also needs G6 (per-subject keys vs backup-expiry window) | claude-db + claude-security, privacy-center card |
| F2 | **AC-A6 pre-tenant security events** (unknown-email login fail, throttle hits) in a minimal global store with retention | needs G1 (new global table → ADR, T-0098) | T-0098 → claude-db table, T-0093 writes it |
| F3 | **AC-A5 hash chain** (optional) | optional; no global sequence (would leak volume, T-0090 D4) | claude-security to decide keep/drop |
| F4 | **AC-A7 auth log scan** (no e-mail/token/code/hash in logs of the AUTH suite) | the auth suite is T-0093; T-0092 scans the logs of its own endpoints (`tenancy_api.rs`) | T-0093 |
| F5 | **PII in audit** (`before_pii_enc/after_pii_enc` under the tenant DEK) | no crypto crate / DEK yet; T-0092 entities hold no personal data, credential fields are masked | secrets/crypto card (ADR-0013) |
| F6 | **Payroll IBAN write** (`legal_entities.payroll_iban_enc/bidx/last4/key_version`) | same ADR-0013 crypto; T-0092 exposes `payroll_iban_last4` read-only, input rejects any IBAN field (400) | secrets/crypto card, then claude-backend |
| F7 | **Client IP in audit** (`audit_events.ip`) | needs the trusted-proxy rule of the deployment (ALB `X-Forwarded-For`), else spoofable | claude-devops + claude-backend |
| F8 | **Seed the permission codes** `platform.company.read/update`, `platform.settings.read/update`, `platform.audit.read` into `permissions` + default roles (OWNER all; HR_ADMIN company read/update, settings read, audit read per UX 02) | access crate | T-0094 (codes exported as `tenancy::PERMISSIONS`, `audit::AUDIT_READ`) |
| F9 | Wire the real `AccessControl` and the session middleware in `bins/api/src/main.rs` (today `build_router` = deny-all, no principal → every `/v1/` call is 401) | T-0093 / T-0094 | T-0093 (middleware inserts `access::Principal`), T-0094 (`AccessControl` impl) |
| F10 | Card text conflict: T-0092 says "the trait itself is defined by T-0094" AND "stub trait until T-0094 lands". Resolved as: T-0092 put a minimal stub (`access::AccessControl` + `DenyAll`) in the empty `access` crate; T-0094 owns and may reshape it | — | claude-orch: note in T-0094 |
