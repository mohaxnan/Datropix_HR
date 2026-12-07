# SPEC — Platform core (tenancy · identity · access · audit · secrets)

> Status: APPROVED v1.0 (Owner 2026-12-07) · Phase 2 · Depends on: Phase 1 foundation · Owner approval: pending

## 1. Goal
A secure multi-company base: every request knows WHO (user), WHERE (tenant) and WHAT they may do,
every sensitive change is recorded, and one company can never see another's data. The pilot company is
tenant #1; company #2 must need no code change.

## 2. Users & permissions
| Role (default, per tenant) | Can |
|----------------------------|-----|
| OWNER (company owner) | everything in the tenant incl. integrations, roles, settings |
| HR_ADMIN | all HR data and actions, no role/integration management |
| HR_OFFICER | daily HR work; payroll read-only |
| MANAGER | own team (scope TEAM): view, approve |
| EMPLOYEE | self (scope SELF) |
| PLATFORM_ADMIN (us) | tenant lifecycle only, via platform-admin; never reads tenant HR data by default |
Permissions are fine-grained codes (`module.resource.action`), grouped into roles; tenant may create
custom roles (Phase 2 late). v1 in use: Owner only, but all roles exist and are tested.

## 3. Entities
domain-model.md §1 (Tenant, LegalEntity, User, UserMembership, Role, Permission, TenantSetting,
FeatureFlag, IntegrationConnection, AuditEvent).

## 4. Screens (web)
Login · MFA setup/verify · Forgot/reset password · Company profile + legal entities · Users (invite,
deactivate) · Roles & permissions matrix · Settings (grouped, each with description and default) ·
Audit log viewer (filter by actor/entity/date) · My account (password, MFA, recovery codes, language) · **Privacy center** (PDPL): consent ledger, data map, retention rules and legal holds, data-subject requests (30-day clock), disclosure log, sub-processor list, incident record.

## 5. Workflows
- Invite user → email link (expires 48h) → set password → MFA → active.
- Login: email + password (argon2id) → MFA (TOTP) mandatory for OWNER/HR_ADMIN → session (httpOnly
  secure cookie, rotating, idle timeout 30 min, absolute 12 h — settings).
- Lockout after 5 failed attempts (15 min), audited. Password reset invalidates all sessions.
- MFA recovery: 10 one-time recovery codes shown once at setup (hashed). Because the Owner is the only v1 user, a documented break-glass procedure exists in the runbook.
- Web session cookie: `Secure; HttpOnly; SameSite=Lax`, same-site API domain, CSRF token on state-changing requests, Origin check. Mobile (Phase 5): short-lived access token plus a rotating refresh token in the device secure store.
- A session is bound to one tenant; switching company issues a new session (ADR-0002 A1.4).
- SSO (Microsoft/Google): designed now (UserMembership ↔ external identity), built when a customer needs it.

## 6. Rules
- Every API call: authenticated (except login/reset/health) → tenant context set in DB tx → permission
  checked in service layer. UI hiding is never security.
- Tenant context missing → zero rows (RLS fail-closed), and the request errors.
- Secrets: KMS envelope encryption; plaintext only in memory of the calling service; every read audited.

## 7. Settings per company
timezone, weekend days, work week, currency, default language, session timeouts, MFA policy,
password policy, Hijri/Gregorian display preference.

## 8. Side-by-side
Users/roles are native (not synced from Jisr). Employees link to users later (self-service, Phase 5).

## 9. Alerts / documents / reports
Security alerts to OWNER: new admin user, role change, failed-login burst, integration secret change.

## 10. Audit (must log)
login success/fail, MFA changes, user invite/deactivate, role/permission changes, setting changes,
secret create/read/revoke, legal entity changes.

## 11. Out of scope
SSO build, custom role builder UI (late Phase 2 if time), platform-admin console (Phase 7).

## 12. Acceptance criteria
- [ ] Isolation suite: tenant A cannot read/write tenant B via API AND via SQL as app role
- [ ] Permission matrix test: every role × every endpoint
- [ ] Missing tenant context = error + zero rows
- [ ] All §10 events audited with before/after
- [ ] MFA enforced for OWNER/HR_ADMIN; lockout works; reset kills sessions
- [ ] All screens ar/en, RTL, all states (loading/empty/error/denied)
- [ ] Privacy center: DSR export produces the subject's data from the data map; retention job deletes or anonymizes per rule and skips legal holds; audit PII shreddable (ADR-0013)
- [ ] Recovery codes work once each; CSRF test
