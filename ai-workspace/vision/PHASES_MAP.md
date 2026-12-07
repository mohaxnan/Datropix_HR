# PHASES MAP — Full Roadmap

Single roadmap for the project. Which phase is CURRENT is written only in STATUS.md.
Each phase has a detailed file in phases/. A phase starts only when the previous
phase's acceptance gates pass AND the Owner approves (except Phase 0, which runs
alongside Phase 1).

> Strategy ADR-0006 (private): run alongside the pilot's existing HR system first.
> First company: a pilot manufacturing company.

```
Phase 0  Groundwork & decisions        incl. reference map of the incumbent system (T-0017, private) — parallel with Phase 1
Phase 1  Engineering foundation        repo, skeletons, CI gate, staging, monitoring, backups
Phase 2  Platform core                 tenant, users, roles, RLS, audit, request/approval engine
Phase 3  Connectors & unified view     NEW — HR-system sync (read), ClickUp, Google Drive archive,
                                       one dashboard; then write-through actions with confirmation
Phase 4  Core HR in shadow mode        employees, attendance, leave, payroll, EOS, loans…
                                       calculated in parallel + comparison reports vs the source system
Phase 5  Mobile app                    Expo app for employee / manager / HR + offline
Phase 6  Cutover at the pilot          module by module when numbers match + Owner approves
Phase 7  Expansion                     other companies · gov integrations · QR forms · AI assistant
```

Old numbering (before 2026-12-07 update): 3 Core HR → now 4 · 4 Mobile → now 5 ·
5 Pilot → now 6 Cutover · 6 Expansion → now 7. Phase files renamed accordingly.

Mapping to the Owner's "next steps" checklist:

| Owner step | Phase |
|------------|-------|
| ☐ Choose name, verify domain + trademark | 0 |
| ☐ Set up project: Rust, React, PostgreSQL, tests, auto-deploy, staging | 1 |
| (new) Connect to the existing HR system / ClickUp / Drive, side-by-side | 3 |
| ☐ Foundation: companies, users, permissions, per-company isolation | 2 |
| ☐ Core modules: employees, attendance, leave, payroll | 3 |
| ☐ Mobile app for employee and manager | 4 |
| ☐ Try the system with one or two companies | 5 |
| ☐ Gov integrations, QR paper forms, AI assistant, Jisr migration | 6 |

---

## Phase 0 — Groundwork & decisions
**Goal:** every decision that blocks code or the business is made and recorded.
**Deliverables:** product name chosen + domain/trademark checked; cloud provider (AWS vs
Azure, Saudi region) decided; third-party API terms reviewed + lawyer questions prepared (private); PDPL
requirements checklist; gov-integration research notes; Saudi labor-law rules needed for
leave/payroll (research notes, to be verified by the Owner/an expert).
**Gates:** every item is an ADR (ACCEPTED) or a knowledge/ file the Owner has read.
**Out of scope:** any production code.

## Phase 1 — Engineering foundation
**Goal:** an empty-but-real product that builds, tests, deploys to staging automatically.
**Deliverables:** monorepo layout; Rust/Axum skeleton with /health; PostgreSQL +
migrations; React/Vite/TS skeleton with Tailwind + shadcn, RTL/LTR switch, i18n (ar/en),
Hijri/Gregorian date helper; OpenAPI contract file + generated client; CI blocking merges
on failing tests; staging environment (region per ADR-0004, synthetic data only); monitoring + alerting; daily DB
backup with a tested restore.
**Gates:** a PR with a failing test cannot merge; merge to main auto-deploys to staging;
health check alert fires when the API is stopped; restore from backup demonstrated.
**Out of scope:** business features, auth, tenants.

## Phase 2 — Platform core
**Goal:** multi-tenant platform skeleton that is secure by construction.
**Deliverables:** tenant (company) model + platform-admin tenant creation; users, login,
sessions; roles & permissions (employee / manager / HR / company admin / platform admin);
RLS on every tenant-owned table with an app role that cannot bypass it; audit log
(who/what/when, before/after); SSO design (Microsoft/Google) — implementation can land
late in this phase or in Phase 3; web screens for login, company settings, users & roles.
**Gates:** automated isolation suite proves cross-tenant read/write is impossible
(API and direct SQL with the app role); permission matrix tests; audit entries for every
mutating permission/user action.
**Out of scope:** HR modules.

## Reference-map additions (2026-12-07)
Phase 2 gains legal entities per tenant + a configurable
request/approval engine; Phase 3 gains contracts, document-expiry alerts, pay groups, loans,
custody, violations, and explicit EOS/absence rules. API rules → ADR-0005.

## Phase 3 — Connectors & unified view
See phases/PHASE3_CONNECTORS.md (stub; detail private).

## Phase 4 — Core HR modules (shadow mode + comparison reports)
**Goal:** a company can run its monthly HR cycle in the system.
**Order:** Employees (profile, contract, documents in S3, org structure) → Attendance ‖
Leave (policies, balances, requests, approvals) → Payroll (components, allowances,
deductions, GOSI contributions, end-of-service, payroll run, approval, payslips, WPS/bank
file format prepared).
**Gates:** payroll test suite with real-world cases signed off by the Owner; every payroll
change audited; leave balances match labor-law rules from Phase 0 research; all screens
ar/en + RTL + Hijri.
**Out of scope:** live government integrations (data model must be ready for them).

## Phase 5 — Mobile app
**Goal:** employees and managers use the phone for daily actions.
**Deliverables:** Expo app (iOS/Android); role-based menus (employee: attendance, leave,
payslip, requests · manager: approvals, team reports · HR: most daily work); offline
queue for attendance and forms with sync on reconnect; push notifications; same backend
and permissions.
**Gates:** offline check-in syncs correctly with no duplicates; role menus verified; store
builds produced.
**Out of scope:** heavy setup screens (stay on web).

## Phase 6 — Cutover at the pilot company (was "Pilot")
**Goal:** one or two real companies run on the system.
**Deliverables:** (production environment already exists since Phase 3 — T-0024) onboarding of pilot companies
(Excel import for their initial data — minimal version), support runbook, incident
process, pilot feedback converted into backlog cards.
**Gates:** pilot company completes at least one full payroll cycle; no P1 incident open;
backups + restore verified in production.

## Phase 7 — Expansion (parallel tracks, each with its own phase file when started)
- **6A Government integrations:** Mudad, GOSI, Qiwa, Muqeem.
- **6B QR paper forms:** Typst PDFs, QR random IDs, mobile scan + document scanner,
  backend rxing, AI field reading with human confirmation, background queue.
- **6C AI assistant:** in-app assistant (Haiku-class model), tools: navigate, highlight
  (driver.js), pre-fill; user-guide grounded; same permissions; final click by user.
- **6D Jisr migration:** API-key import (after legal sign-off), full Excel import with AI
  column mapping, migration summary approval screen.
