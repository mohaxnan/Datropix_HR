# PHASE 1 — ENGINEERING FOUNDATION

> Status: see STATUS.md · Phase owner: claude-orch · Approver: Owner
> Prerequisite: BLUEPRINT approved (ADR-0007) · ADR-0003 (repo layout) ACCEPTED. Staging task needs ADR-0004 (cloud).
> Version 1.0 — 2026-12-07

## Objective
A real, empty product: it builds, its tests gate every merge, and every merge deploys
to a staging environment (region per ADR-0004: KSA if live, else AWS UAE with synthetic data only) with monitoring and backups. All later phases
are built on this — quality here prevents crashes later.

## Deliverables

| ID | Deliverable | Task | Lane |
|----|-------------|------|------|
| D1.1 | Repo initialized with agreed layout, .gitignore, .env.example, README, toolchain pins (rust-toolchain.toml, .nvmrc) | T-0007 | claude-devops |
| D1.2 | Rust/Axum backend skeleton: config, structured JSON logging with request_id, error format, `/health`, test harness | T-0008 | claude-backend |
| D1.3 | PostgreSQL local (Docker Compose) + migration tool + app DB role (non-superuser, no BYPASSRLS) + test DB per test run | T-0009 | claude-backend |
| D1.4 | OpenAPI contract file + generated TS client for web/mobile | T-0010 | claude-backend |
| D1.5 | React/Vite/TS web skeleton: Tailwind + shadcn + Motion, ar/en i18n, RTL/LTR switch, layout shell, calls /health via generated client | T-0011 | claude-web |
| D1.6 | Date utilities: Hijri ↔ Gregorian display (web), storage convention documented (CONSTRAINTS §6: instants UTC, civil dates DATE, original Hijri kept) | T-0012 | claude-web |
| D1.7 | CI: build + lint + all tests for backend and web on every PR; merge blocked on failure | T-0013 | claude-devops |
| D1.8 | Staging environment (region per ADR-0004) + auto-deploy on merge to main | T-0014 | claude-devops |
| D1.9 | Monitoring + alerting (uptime + error rate) and daily DB backup with a tested restore runbook | T-0015 | claude-devops |
| D1.10 | Independent review of the foundation + testing conventions doc | T-0016 | claude-qa |

## Acceptance gates
- [ ] `git clone` → documented setup → app running locally in under 30 minutes
- [ ] A PR with a deliberately failing test cannot be merged
- [ ] Merge to main deploys to staging automatically
- [ ] Web shows Arabic RTL by default, switches to English LTR, shows a Hijri + Gregorian date
- [ ] Stopping the staging API triggers an alert
- [ ] Backup restored into a fresh DB, documented in runbook
- [ ] App DB role verified: not superuser, not BYPASSRLS
- [ ] claude-qa review APPROVED

## Out of scope
Auth, tenants, users, any HR feature, mobile app.

## Notes / known setup facts
- Rust toolchain is NOT installed on the Owner's machine yet (checked 2026-12-07). Node v24 is.
- Project lives at `C:\dev\Datropix_HR` (outside OneDrive, decided 2026-12-07).
