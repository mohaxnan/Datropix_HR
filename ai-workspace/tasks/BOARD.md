# TASK BOARD

One row per card. Written by claude-orch only; authors move card files and claude-orch syncs this board (PROTOCOL.md §5).
Card files live in the folder matching their status. IDs are never reused.
Next free ID: **T-0268**

Legend: ⬜ BACKLOG · 🔵 ACTIVE · 🟠 BLOCKED · 🟣 REVIEW · ✅ DONE. 🟣 PR #N = the card file lives in that open PR, not yet on main.

## Phase 0 — Groundwork (parallel with Phase 1)

| ID | Title | Role | Owner | Status | Prio | Depends on |
|----|-------|------|-------|--------|------|------------|
| T-0001 | Check product name candidates | claude-research | claude-research | ✅ | P2 | — |
| T-0002 | Cloud provider research (AWS vs Azure) | claude-research | claude-research | ✅ | P1 | — |
| T-0003 | Third-party API terms + lawyer questions (private) | claude-research | claude-research | 🟠 | P1 | — (blocked: no web access in session; partial work in private repo) |
| T-0004 | PDPL compliance checklist | claude-research | claude-research | ✅ | P1 | — |
| T-0005 | Gov integrations research | claude-research | claude-research | ✅ | P2 | — |
| T-0006 | Labor-law rules for leave & payroll | claude-research | claude-research | ✅ | P2 | — |
| T-0018 | Architecture blueprint | claude-orch | claude-orch | ✅ | P1 | T-0017 |
| T-0019 | Domain model | claude-orch | claude-orch | 🔵 | P1 | T-0017, T-0005, T-0006 |
| T-0020 | Build-order map | claude-orch | claude-orch | ✅ | P1 | T-0018, T-0019 |
| T-0021 | Module specs (Phases 2–4) | claude-orch | claude-orch | 🔵 | P1 | T-0019 |
| T-0022 | Design-system direction | claude-orch | claude-orch | ✅ | P2 | Owner |
| T-0023 | Connector engineering spec (private) | claude-jisr | claude-jisr | ✅ | P1 | T-0017 |
| T-0017 | Reference map (private) | claude-jisr | claude-jisr | 🟣 | P1 | — |

## Phase 1 — Engineering foundation

| ID | Title | Role | Owner | Status | Prio | Depends on |
|----|-------|------|-------|--------|------|------------|
| T-0007 | Initialize monorepo + toolchains | claude-devops | claude-devops | ✅ | P1 | ADR-0003 |
| T-0008 | Rust/Axum backend skeleton | claude-backend | claude-backend | ✅ | P1 | T-0007 |
| T-0009 | PostgreSQL, migrations, DB roles | claude-db | claude-db | ✅ | P1 | T-0008 |
| T-0010 | OpenAPI contract + TS client | claude-backend | claude-backend | ✅ | P2 | T-0008 |
| T-0011 | Web skeleton, RTL + i18n | claude-web | claude-web | ✅ | P1 | T-0007 |
| T-0012 | Hijri/Gregorian date utilities | claude-web | claude-web | ✅ | P2 | T-0011 |
| T-0013 | CI pipeline (merge gate) | claude-devops | claude-devops | ✅ | P1 | T-0008, T-0011 |
| T-0014 | Staging env + auto-deploy | claude-devops | claude-devops | ✅ | P1 | T-0013, ADR-0004 |
| T-0015 | Monitoring, alerts, backups | claude-devops | claude-devops | ✅ | P1 | T-0014 |
| T-0024 | Production environment (KSA), before Phase 3 | claude-devops | claude-devops | ✅ IaC merged — not applied (first apply = T-0046) | P1 | T-0014, T-0015, ADR-0004 |
| T-0025 | API input hardening (no echo of user input) | claude-backend | claude-backend | ✅ | P2 | T-0008 |
| T-0026 | Web calls /health via generated client | claude-web | claude-web | ✅ | P2 | T-0010, T-0011 |
| T-0027 | Design-lint gaps (mixed var values, SVG named colors, physical gradients, one-sided rtl:) | claude-web | claude-web | ✅ | P3 | T-0011 |
| T-0038 | Shared screen states (loading/empty/error/denied/stale) | claude-web | claude-web | ✅ | P1 | T-0011, T-0012 |
| T-0030 | CI Postgres service for DB tests | claude-devops | claude-devops | ✅ | P1 | T-0013 |
| T-0028 | CI touched-areas report (ADR-0014) | claude-devops | claude-devops | ✅ | P1 | T-0013, T-0030 |
| T-0029 | AREA.md maps: backend areas | claude-backend | claude-backend | ✅ | P1 | T-0010 |
| T-0031 | OpenAPI follow-ups (route registration) | claude-backend | claude-backend | ✅ | P1 | T-0010 |
| T-0032 | AREA.md maps: db areas | claude-db | claude-db | ✅ | P1 | T-0009 |
| T-0033 | AREA.md maps: web areas | claude-web | claude-web | ✅ | P1 | T-0011 |
| T-0034 | AREA.md maps: devops areas | claude-devops | claude-devops | ✅ | P1 | T-0030, T-0028 |
| T-0035 | /health checks the database | claude-backend | claude-backend | ✅ | P1 | T-0009, T-0031 |
| T-0036 | DB hardening (deferred T-0009 security S2/S3/S7/S8 + QA R1/R2 + security I6–I8) | claude-db | claude-db | ✅ | P2 | T-0009 |
| T-0040 | Threat model: platform-core auth, sessions, secrets | claude-security | claude-security | ✅ | P1 | platform-core spec, ADR-0002 A1, ADR-0013 |
| T-0016 | Phase 1 independent review | claude-qa | claude-qa | 🟣 stage 3 (#162): all locally runnable gates PASS; gate open only on AWS (G3/G5/G6/G7 staging) + Owner actions (G2, F1, F5, F7) | P1 | T-0008…T-0015 |
| T-0037 | Public/private repo split (ADR-0015) | claude-devops | claude-devops | ✅ | P1 | Owner decision 2026-12-07; public home = mohaxnan/Datropix_HR |
| T-0039 | Phase 2 platform-core + approvals screen flows + Arabic copy | claude-ux | claude-ux | ✅ | P1 | specs platform-core, approvals |
| T-0042 | CI job: IaC guardrails (terraform fmt/validate/test) | claude-devops | claude-devops | ✅ | P2 | T-0014, T-0015, T-0024 |
| T-0043 | CI guard: new #[allow(clippy::disallowed_*)] in backend | claude-devops | claude-devops | ✅ | P2 | T-0031, T-0025 |
| T-0044 | npm scope @datropix: claim + lockfile link check | claude-devops | claude-devops | ✅ | P3 | Owner claims scope |
| T-0045 | DB follow-ups: AREA.md infra/docker/postgres, roles.sql re-run step, ADR-0002 id note | claude-db | claude-db | ✅ | P2 | T-0036 |
| T-0046 | Production first apply + post-apply ACs of T-0024 (break-glass MFA via Identity Center first) | claude-devops | — | 🟠 Owner cloud account | P1 | T-0024, Owner AWS account — Phase 3 gate |
| T-0047 | IaC guardrail gaps: G6 per-file, G9 exec from variable, G10 env-level data-key refs | claude-devops | claude-devops | ✅ | P2 | T-0042 |
| T-0048 | Restore drill on the real migrations | claude-db (+ claude-devops) | claude-db | ✅ | P2 | T-0015, T-0009 |
| T-0049 | Staging DB bootstrap task (one-off ECS bootstrap-migrate) | claude-devops | claude-devops | ✅ | P2 | T-0014, T-0036 |
| T-0050 | Web shell shows today's date, Hijri + Gregorian (G4, F3) | claude-web | claude-web | ✅ | P1 | T-0012, T-0011 |
| T-0051 | CI job for tests/e2e (Playwright), part of ci-gate (G4, F4) | claude-devops | claude-devops | ✅ | P1 | T-0016 e2e suite (PR #45) |
| T-0052 | Dockerfiles for api and worker (G3, F6a) | claude-backend | claude-backend | ✅ | P1 | T-0008 |
| T-0053 | deploy-staging workflow on merge to main (OIDC, deployed-SHA check) (G3, F6b) | claude-devops | claude-devops | ✅ | P1 | T-0052, T-0049, T-0014 |
| T-0054 | First staging apply + G5 alert drill + G6 cloud restore drill (F6c, F8) | claude-devops | — | 🟠 Owner AWS account | P1 | T-0053, Owner AWS account |
| T-0055 | Staff/contractor NDA template + who signs (PDPL §13, F7) | claude-research | claude-research | ✅ | P1 | T-0004 |
| T-0056 | Root .gitignore secret patterns + CI secret-scan step (F10, F5) | claude-devops | claude-devops | ✅ | P2 | T-0013 |
| T-0057 | Private-paths guard: case-insensitive + wider patterns (F14, T-0037 m2) | claude-devops | claude-devops | ✅ | P2 | T-0037 |
| T-0058 | Local setup works as documented (G1, F15) | claude-backend | claude-backend | ✅ | P1 | T-0035 |
| T-0059 | Merge identity check: commit e-mails must be noreply (F1, optional) | claude-devops | — | ✅ | P3 | T-0013 |
| T-0060 | Today's date also in the mobile menu (<640px) | claude-web | claude-web | ✅ | P3 | T-0050 |
| T-0061 | CI job runs the restore drill when migrations or roles.sql change | claude-devops | — | ✅ | P1 | T-0048 |
| T-0062 | IaC guard hardening: G6/G10 text-check gaps + T-0047 review notes | claude-devops | — | ✅ | P2 | T-0047 |
| T-0063 | Per-service ECS execution roles; only bootstrap reads the migrator URL (issue 2026-12-10_0030, HIGH before prod) | claude-devops | claude-devops | ✅ | P1 | T-0049 — gate for production go-live |
| T-0064 | /health reports the build version (git SHA) for the deploy check | claude-backend | claude-backend | ✅ | P1 | T-0052 — used by T-0053 |
| T-0065 | Private-paths guard v2: remaining gaps after T-0057 | claude-devops | — | ✅ | P2 | T-0057 |
| T-0066 | Dockerfile pin follow-ups: lines before `# syntax=`, pin .dockerignore | claude-devops | — | ✅ | P3 | T-0043 |
| T-0067 | Bootstrap path follow-ups: G11 covers states:* on the deploy role, README step 7 wording, EventBridge pattern tests | claude-devops | — | ✅ | P2 | T-0049 — before T-0024 apply |
| T-0068 | Supply chain: cargo-deny (git/registry sources, advisories, licenses) in CI | claude-devops | — | ✅ | P2 | T-0013 |
| T-0069 | New-release migrations run before the services roll (blocker for STAGING_DEPLOY_ENABLED) | claude-devops | — | ✅ | P1 | T-0053, T-0049 |
| T-0070 | Production deploy workflow; no SHA in public /health (A1) | claude-devops | — | ⬜ | P2 | T-0046, T-0069, T-0071 |
| T-0071 | Exec-role + deploy-staging follow-ups (#90/#91 notes) | claude-devops | — | ✅ | P2 | T-0063, T-0053 |
| T-0072 | Bootstrap/migrate image built with the release (unblocks T-0069 guard) | claude-backend (+ claude-devops) | — | ✅ | P1 | T-0052, T-0069 |
| T-0073 | T-0069 follow-ups (guard test gaps, hash scope, naming) | claude-devops | — | ✅ | P3 | T-0069 |
| T-0074 | roles.sql + app DB ownership work with a non-superuser RDS master (blocks first RDS bootstrap) | claude-db | — | ✅ | P1 | T-0072, T-0049 |
| T-0075 | Bootstrap-migrate image to ECR (repo, artifact, push; CI acceptance run) | claude-devops | — | ✅ | P1 | T-0072, T-0053 |
| T-0076 | bootstrap-migrate refuses system databases as the target | claude-backend | — | ✅ | P3 | T-0072 |
| T-0077 | IaC text-guard follow-ups (deploy-role attachments, managed-policy ARNs, tftest modules, G0 locale) | claude-devops | — | ✅ | P2 | T-0062, T-0067 |
| T-0078 | Treat kms:ReEncryptFrom like Decrypt in G10 (ruling + guard) | claude-security → claude-devops | — | ✅ | P3 | T-0062 |
| T-0079 | Policy guards over the rendered plan JSON | claude-devops | — | ⬜ | P2 | T-0054, T-0070 |
| T-0080 | Bootstrap/roles follow-ups from T-0074 and T-0072 reviews | claude-db | — | ✅ | P3 | T-0074, T-0072 |
| T-0081 | CI iac job runtime (near its 10 min limit) | claude-devops | — | ✅ | P1 | T-0077 |
| T-0082 | Small infra hardening bundle (ECR retention vs pin, partition, drill container flags) | claude-devops | — | ✅ | P3 | T-0075, T-0061 |
| T-0083 | Small DB follow-ups (SET-without-INHERIT, README ON_ERROR_STOP, drill tamper text) | claude-db | — | ✅ | P3 | T-0080, T-0048 |
| T-0084 | roles.sql membership check: ADMIN-without-SET case (security N1 on #137) | claude-db | — | ✅ | P3 | T-0083 |
| T-0085 | Repo-guard hygiene (private hash list refresh, canonical copies vs char check, CI.md rows) | claude-devops | — | ✅ | P3 | T-0065, T-0066 |
| T-0086 | G13(h) wrap forms, secret-read alert coverage, hash-selection edge (security F1-F3 on #144/#145) | claude-devops | — | ✅ | P3 | T-0071, T-0073 |
| T-0087 | G13 text guard: one more wildcard form (security N1 on #155) | claude-devops | — | ✅ | P3 | T-0086 |
| T-0088 | Deploy-only vars in .env.example; README for .github/ and infra/docker/postgres/ (T-0016 stage 3 N1, N2) | claude-devops | — | ✅ | P3 | T-0016 |
| T-0089 | README for backend/bins/bootstrap-migrate/ (T-0016 stage 3 N2) | claude-backend | — | ✅ | P3 | T-0016 |

## Dependency graph (Phase 1)

```
ADR-0003 ─▶ T-0007 ─┬─▶ T-0008 ─┬─▶ T-0009
                    │           └─▶ T-0010 ─┐
                    └─▶ T-0011 ─▶ T-0012    │
                    T-0008 + T-0011 ─▶ T-0013 ─▶ T-0014 (needs ADR-0004) ─▶ T-0015
                    all ─▶ T-0016 (review)
```

## Phases 2–6
Cards are created by claude-orch when the previous phase's gates pass. See phases/.
Exception (Owner, 2026-12-11): Phase 2 wave 1 is built and tested locally while the Phase 1 gate waits only on AWS + Owner actions; nothing deploys until that gate closes.

| ID | Title | Role | Owner | Status | Prio | Depends on |
|----|-------|------|-------|--------|------|------------|
| T-0090 | Phase 2 schema A: tenancy, access, audit tables (RLS) | claude-db | claude-db | ✅ | P1 | T-0009, T-0083 |
| T-0091 | Phase 2 schema B: identity tables (reduced by ADR-0017: OIDC login state, event-feed mark, jti cache, users issuer+sub link) | claude-db | claude-db | 🟣 PR #226 | P1 | T-0090, T-0098, T-0100 |
| T-0092 | Backend: tenancy + audit crates, company/legal-entity/settings API | claude-backend | claude-backend | ✅ (#180) | P1 | T-0090 |
| T-0093 | Backend: identity crate — OIDC BFF client to Keycloak, sessions, CSRF, logout, event feed, invites, membership deactivate (reduced by ADR-0017) | claude-backend | — | ⬜ | P1 | T-0091, T-0092, T-0094, T-0098, T-0103, T-0104 |
| T-0094 | Backend: access crate (permission codes, default roles, require(), roles/assignment API) | claude-backend | claude-backend | ✅ (#196) | P1 | T-0090, T-0092 |
| T-0095 | Web: login redirect/callback, tenant select, signed-out + Keycloak Arabic RTL theme (reduced by ADR-0017) | claude-web | — | ⬜ | P1 | T-0093 |
| T-0096 | Web: company + legal entities, users, roles matrix, settings, audit viewer | claude-web | claude-web | 🔵 part A ✅ (#187), part B waits T-0093 | P1 | T-0092, T-0093, T-0094 |
| T-0097 | ADR-0016 SSO design + identity design check vs T-0040 | claude-security | — | ✅ | P1 | T-0040 |
| T-0098 | ADR-0002 A2 + ADR-0013 amendment (pre-tenant global state, platform key; T-0040 G1/G2/G6) | claude-security | claude-security | ✅ | P1 | T-0040 |
| T-0099 | Tenant create/suspend + platform-admin auth + break-glass (PHASE2 deliverable 1) | claude-backend | — | ⬜ | P1 | T-0092, T-0093, T-0094 |
| T-0100 | ADR-0017 Identity via Keycloak (reuse, Owner direction 2026-12-12) | claude-security | claude-security | ✅ | P1 | T-0098 |
| T-0101 | Research: build vs reuse — license/governance check | claude-research | claude-research | ✅ | P2 | — |
| T-0102 | DevOps: local Keycloak spike (Arabic RTL login, TOTP, lockout) | claude-devops | claude-devops | ✅ (#199) | P1 | T-0100 |
| T-0103 | DevOps: Keycloak runtime — local compose + KSA IaC | claude-devops | claude-devops | ✅ (#224) | P1 | T-0100, T-0102 |
| T-0104 | Security: Keycloak realm baseline as code + config tests | claude-security | claude-security | 🟣 PR #232 | P1 | T-0100, T-0102 |
| T-0105 | Docs: spec + domain model update for identity by Keycloak | claude-orch | claude-orch | ✅ (#217) | P2 | T-0100 |
| T-0106 | DevOps: CI step for the isolation suite (tests/isolation) | claude-devops | claude-devops | ✅ (#210) | P1 | T-0041 |
| T-0107 | Backend: audit denied role/permission changes (T-0094 S3) | claude-backend | claude-backend | ✅ (#222) | P2 | T-0094 |
| T-0108 | DB: contract step — drop users.password_hash + auth_find_user | claude-db | — | ⬜ | P2 | T-0091, T-0093 |
| T-0109 | Backend: secrets crate — envelope encryption (ADR-0013), local dev key | claude-backend | — | ⬜ | P1 | T-0092 |
| T-0110 | Backend: jobs + outbox crate and worker runtime (ADR-0010) | claude-backend | — | ⬜ | P1 | T-0092 |
| T-0111 | Files module: storage per company; first user = the file beside a payroll entry | claude-devops + claude-backend + claude-web | claude-backend + claude-web | 🔵 F0–F3 on main (#404, #408, #414, #416, #419) | P0 | T-0109, T-0110; last part T-0180 |
| T-0112 | DB + Backend: privacy center (PDPL) | claude-db | — | ⬜ | P1 | T-0109, T-0110 |
| T-0113 | Backend: request & approval engine (deliverable 9) | claude-backend | — | ⬜ | P1 | T-0094, T-0110 |
| T-0114 | Security: external penetration test — readiness pack + findings loop | claude-security | — | ⬜ | P1 | Phase 1 gate, T-0093, T-0099 |
| T-0115 | QA + UX: user acceptance testing with a real person | claude-qa | — | ⬜ | P1 | T-0093, T-0095, T-0096 |
| T-0116 | Hardening backlog: non-blocking review findings, fixed in one pass at phase end | claude-security | — | ⬜ | P2 | — |
| T-0041 | Cross-tenant isolation suite, API + SQL (Phase 2) | claude-qa | claude-qa | 🔵 part 1 ✅ (#191), part 2 waits T-0091/T-0093 | P1 | T-0090…T-0094, T-0098, T-0099, T-0009, T-0031, T-0040 |

## Phase 4 — Core HR features (whole-feature builds, fast lane)
Build order and what can run side by side: `phases/ROADMAP_CORE_HR.md`.

| ID | Title | Role | Owner | Status | Prio | Depends on |
|----|-------|------|-------|--------|------|------------|
| T-0113 | Approvals engine + screens (T-0113b) | claude-backend | claude-backend | ✅ (#269, #273) | P1 | T-0094, T-0110 |
| T-0115a | One-command local demo | claude-devops | claude-devops | ✅ (#261) | P1 | — |
| T-0117 | People core + screens (T-0117b) | claude-backend | claude-backend | ✅ (#264, #265, #266) | P1 | T-0110 |
| T-0118 | Leave v1 + carry-over cap (T-0118b) + screens (T-0118w) | claude-backend | claude-backend | ✅ (#275, #276, #281) | P1 | T-0113 |
| T-0119 | Today board + screens (T-0119w) | claude-backend | claude-backend | ✅ (#282, #280) | P1 | T-0117 |
| T-0120 | Attendance v1 + screens (T-0120w) | claude-backend | claude-backend | ✅ (#283, #285) | P1 | T-0117 |
| T-0121 | Payroll v1 + screens (T-0121w) | claude-backend | claude-backend | ✅ (#291, #290) | P1 | T-0117, T-0120 |
| T-0122 | End of service + loans + screens (T-0122w) | claude-backend | claude-backend | ✅ (#295, #296) | P1 | T-0121 |
| T-0123 | HR letters (Typst PDF, QR verify) + screens (T-0123w) | claude-backend | claude-backend | ✅ (#306, #312) | P1 | T-0113 |
| T-0124 | Custody + discipline + screens (T-0124w) | claude-backend | claude-backend | ✅ (#299, #303) | P1 | T-0121, T-0122 |
| T-0125 | EOS custody clearance + deduction caps art. 66/92 | claude-backend | claude-backend | ✅ (#311) | P1 | T-0122, T-0124 |
| T-0126 | Employee self-service (payslip PDF, /v1/me/summary) + screens | claude-backend | claude-backend | ✅ (#323, #321) | P1 | T-0121, T-0123 |
| T-0127 | Legal verification: violations table, art. 66/72/84/85/92 vs official text | claude-research | claude-research | ✅ (#320) | P1 | T-0124, T-0125 |
| T-0128 | Legal fixes from T-0127 (art. 68/69/70/93, EOS base, violations table) | claude-backend | claude-backend | ✅ (#322) | P1 | T-0127 |
| T-0129 | Reports + Excel export | claude-backend | claude-backend | ✅ (#332, screens #341) | P1 | T-0121, T-0122 |
| T-0130 | In-app notifications + proactive alerts + screens (T-0130w) | claude-backend | claude-backend | ✅ (#334, screens #329) | P1 | T-0110, T-0117 |
| T-0131 | Hide internal investigation notes from the employee's own violations view (q323-1) | claude-backend | claude-backend | ✅ (#331) | P1 | T-0126 |
| T-0132 | Complete one-command demo for UAT (roles, worker, six users, locked payroll) | claude-devops | claude-devops | ✅ (#339) | P1 | T-0115 |
| T-0133 | Web: EOS custody resolution, carried deductions, art. 69 date check | claude-web | claude-web | ✅ (#343) | P1 | T-0125, T-0128 |
| T-0134 | Web main chunk split + lower size budgets | claude-web | claude-web | ✅ (#348) | P2 | — |
| T-0135 | Migration 0029: platform.* permission codes + registry/catalogue guard | claude-db | claude-db | ✅ (#351) | P1 | T-0132 |
| T-0136 | HR user and his own violation: hide notes, block self-record and self-cancel (t131-2) | claude-backend | claude-backend | ✅ | P1 | T-0131 |
| T-0137 | Web copy + usability polish before UAT | claude-web | claude-web | ✅ | P1 | T-0129, T-0133 |
| T-0138 | Demo runs on Windows + first live run findings | claude-orch | claude-orch | ✅ (#391) | P1 | T-0132 |
| T-0139 | One OTP prompt per sign-in | claude-devops | claude-devops | ✅ (#362) | P1 | T-0138 |
| T-0140 | Backend fixes from the live run (names, manager scope, payroll lock vs open objection) | claude-backend | claude-backend | ✅ (#376) | P1 | T-0138 |
| T-0141 | Web fixes from the live run (mobile width, menu by permission, names) | claude-web | claude-web | ✅ (#376) | P1 | T-0140 |
| T-0142 | Violations: notice, statement, objection, refund, timeline (backend) | claude-backend | claude-backend | ✅ (#373) | P0 | T-0136 |
| T-0143 | Violations screens, employee and HR | claude-web | claude-web | ✅ (#373) | P0 | T-0142 |
| T-0143b | Violations: lighter penalty, fines register, filters, notes audit | claude-backend | — | ⬜ · additions from the deep read 2026-12-25 in the card | P2 | T-0143 |
| T-0144 | Shifts and roster: patterns, three kinds, draft and publish | claude-backend | claude-backend | ✅ (#377) | P0 | T-0120 |
| T-0144w | Shifts and roster screens (spec 07) | claude-web | claude-web | ✅ (#377) | P0 | T-0144 |
| T-0145 | Editable roles and permissions (backend; screens T-0145w PR #374) | claude-backend | claude-backend | ✅ (#369) | P0 | — |
| T-0145b | Team reach for employee files, payroll, EOS | claude-backend | — | ⬜ | P1 | T-0145, T-0181 B1 |
| T-0146 | Settings hub | claude-web | claude-backend | ✅ (#379) | P0 | T-0145 |
| T-0146w | Settings hub screens (spec 08) | claude-web | claude-web | ✅ (#380) | P0 | T-0146 |
| T-0147 | Request designer | claude-backend | claude-backend | ✅ (#383) | P0 | T-0146 |
| T-0147w | Request designer screens (spec 10) | claude-web | claude-web | ✅ (#382) | P0 | T-0147 |
| T-0157 | Company-set policy values: overtime, day divisor, loan limits, probation, late rounding (list in T-0146w card) | claude-backend | — | ⬜ split: T-0170, T-0149, T-0211, T-0206 | P0 | T-0146 |
| T-0155 | Release build, prebuilt Windows bundle, latency report | claude-devops | claude-devops | ✅ (#391) | P1 | T-0138 |
| T-0148 | Tasks module (spec 11): A1 + A2 + W1 on main; A3 and the rules screen of W2 are built inside T-0199, the templates page in T-0209 | claude-backend + claude-web | claude-backend | 🔵 (#389, #390); W2 rules screens merged (#449) | P0 | — |
| T-0154 | Loans + custody lifecycle (spec 13): B1, B2, W1, W2, B3 server + W3 web on main; 0062 objection period from the day he is told merged (#550); area 6 | claude-backend + claude-web | claude-backend | 🔵 (#392) (#432) (#486) (#507) (#512) (#504) (#530) (#535) (#550) | P0 | — |
| T-0158 | Settings follow-up | claude-web | claude-web | ✅ (#384) | P1 | T-0146w |
| T-0159 | Employee's own area (spec 12); roadmap, area 4 | claude-web | — | ⬜ | P0 | — |
| T-0160 | No automatic approval of money requests | claude-backend | claude-backend | ✅ (#388) | P0 | — |
| T-0161 | Fast demo on main: prebuilt bundle, new modules seeded | claude-devops | claude-devops | ✅ (#391) | P1 | T-0155 |
| T-0162 | Demo upgrade refreshes the sign-in settings | claude-devops | claude-devops | ✅ (#393) | P1 | T-0161 |
| T-0163 | Loans follow-up: locked months, payout right, uncovered balance | claude-backend | claude-backend | ✅ (#394) | P1 | T-0154 |
| T-0164 | Payroll never locks with loan deductions that changed after calculation | claude-backend | claude-backend | ✅ (#395) | P1 | T-0163 |
| T-0165 | Clear messages when payroll and loan changes collide | claude-web | claude-web | ✅ (#396) | P1 | T-0164 |
| T-0166 | An approved loan change always ends in a visible state | claude-backend | claude-backend | ✅ (#397) | P1 | T-0164 |
| T-0167 | A payroll deduction or addition can be saved, has an Arabic name, and shows that name everywhere | claude-web | claude-web | ✅ (#398) | P0 | T-0121 |
| T-0168 | Payroll slice 1: deduction from the employee's file, handover sheet, previous salaries, names in Excel (spec 14) | claude-backend + claude-web | claude-backend + claude-web | 🟣 on main (#403, #406); waits for claude-ux and the Owner's try | P0 | T-0167 |
| T-0169 | Sick leave is paid by its legal tiers in payroll; attendance that is not priced is shown | claude-backend | claude-backend | ✅ (#399) | P0 | T-0121, T-0118 |
| T-0156 | Backend speed: repeated queries, PDF cost | claude-backend | claude-backend | ✅ (#385) | P1 | T-0155 |
| T-0171 | Department head really approves (small early fix) | claude-db + claude-backend + claude-web | claude-backend | ✅ (#401) | P0 | — |
| T-0180 | Free name for an addition or deduction, remembered (payroll slice 1b) | claude-db + claude-backend + claude-web | claude-backend | ✅ (#412); the Owner's walkthrough follows on the demo | P0 | T-0168, T-0169 |
| T-0179 | Social insurance scheme recorded per Saudi employee (small early fix) | claude-db + claude-backend + claude-web | — | ⬜ · additions from the deep read 2026-12-25 in the card | P0 | T-0168, T-0169, T-0180 |
| T-0181 | Permission matrix: see, prepare, approve, pay as separate rights | claude-db + claude-backend + claude-web | — | ⬜ · additions from the deep read 2026-12-25 in the card | P0 | **B1 before any real data; B2 and W1 last.** B1: T-0171; B2: T-0179, Owner's decision |
| T-0150 | Payroll slice 2: several paydays, nobody forgotten, proof of receipt | claude-db + claude-backend + claude-web | — | 🔵 spec on main (#501); slice 1 payments (#509, 0056) + slice 2 receipts (0057) merged via #528 2026-12-17; web of slice 1 merged via #518 2026-12-17 (qa APPROVE); web of slice 2 (receipt answer, signed sheet) merged via #540 2026-12-17 (qa APPROVE); corr.against on payments merged via #548 2026-12-17 (qa APPROVE) | P0 | T-0180 (no longer T-0181: permissions last) |
| T-0170 | Payroll slice 3: the company's list of names, entry by Excel | claude-db + claude-backend + claude-web | claude-backend | 🔵 server parts 1 (#443) and 2 (#448, via #470) merged; web part 1 merged (#465); web part 2 names page merged (#491); web leftovers merged (#494); server part 3 join + legal basis (#500, 0054) and limit hints (#503) merged via #521; web part 3 join + basis + hints merged (#511); rest open | P0 | T-0180 |
| T-0182 | A month without any punch never deducts absence | claude-backend | claude-backend | ✅ (#405) | P0 | T-0168 |
| T-0194 | The approver sees for whom and what he decides (server) | claude-backend | claude-backend | ✅ (#431) | P1 | — |
| T-0194w | The approver sees for whom and what he decides (web) | claude-web | claude-web | ✅ (#435) | P1 | T-0194 |
| T-0193 | Loan gaps (server): one early payment once, figures before the payout, facts of a loan change | claude-backend | claude-backend | ✅ (#434) | P1 | T-0154 |
| T-0193w | Loan gaps (web): amount before the payout, one early payment, facts of a loan change | claude-web | claude-web | ✅ (#439) | P1 | T-0193 |
| T-0195 | A report file never looks more final than the screen: warnings and words of the screen in the Excel files (backend) | claude-backend | claude-backend | ✅ (#436); web follow-up (discipline code column) open | P1 | T-0129, T-0191 |
| T-0198 | Payroll work table, server side (item 1: payslips of a selection or a whole run in one PDF) | claude-backend | claude-backend | 🔄 (#440) | P1 | T-0180 |
| T-0196 | Correct a recorded loan payout; close an approved early-payment request without payment | claude-backend + claude-web | claude-backend | ✅ done (server #463 via #470, migration 0047; web #477) | P2 | T-0193 |
| T-0191 | Names instead of ids in report files, departments per legal entity, payroll run notices name entity and month (backend) | claude-backend | claude-backend | ✅ (#429) | P2 | T-0189 |
| T-0191w | Departments of the chosen entity in reports, payroll run notices name month and entity (web) | claude-web | claude-web | ✅ (#430) | P2 | T-0191 |
| T-0192 | A display name for users without an employee record | claude-db + claude-backend + claude-web | — | ⬜ | P2 | T-0191 |
| T-0189 | Remaining faults of the demo walks: a rejected run says why, names instead of codes (web) | claude-web | claude-web | ✅ (#427) | P1 | T-0187 |
| T-0190 | A request on behalf of an employee opens that employee's staff screen (web) | claude-web | claude-web | ✅ (#428) | P1 | T-0188 |
| T-0188 | Built-in requests start from their module | claude-backend + claude-web | claude-backend | ✅ (#423, #424) | P1 | T-0186 |
| T-0187 | Reports keep the chosen legal entity; inbox on a phone; warning count | claude-web | claude-web | ✅ (#425) | P1 | — |
| T-0186 | Request facts come from the record on resubmit | claude-backend + claude-web | claude-backend | ✅ (#420, #424) | P1 | T-0185 |
| T-0185 | A payroll run returned for changes is editable again | claude-backend + claude-web | claude-backend | ✅ (#418, #421) | P1 | — |
| T-0184 | Display faults of the payroll demo walk (web) | claude-web | — | ✅ (#417) | P1 | — |
| T-0183 | Regression tests: a team-limited role cannot make itself department head | claude-backend | claude-backend | ✅ (#411) | P1 | T-0171 |
| T-0149 | Monthly attendance sheet confirmed before payroll | claude-db + claude-backend + claude-web | claude-backend + claude-web | 🔵 parts 1, 2a, 4a, 2b on main (#407, #410, #413, #415); confirm screen #422 on main; parts 3 + 4b on main via #529 (with #525, #527; security APPROVE + merged 2026-12-17); acceptance + Owner try left | P0 | T-0144; last part after T-0150 |
| T-0153 | Cancel, shorten or extend approved leave; return to work | claude-db + claude-backend + claude-web | — | ⬜ · additions from the deep read 2026-12-25 in the card | P0 | T-0169 |
| T-0178 | Missing statutory leave types and the company's own | claude-db + claude-backend + claude-web | claude-backend | ✅ S1 done 2026-12-22: #592 merged 3888e347 (migration 0073; claude-db signed, claude-qa + claude-security APPROVE) → done/; S2–S6 not built → carried to T-0248; T-0247 P0 before any real tenant | P1 | T-0153 |
| T-0151 | Complete many employee files from one Excel file | claude-db + claude-backend + claude-web | — | ⬜ | P0 | T-0171 |
| T-0152 | Exit path: notice, clearance, settlement paid, login closed | claude-db + claude-backend + claude-web | — | ⬜ · additions from the deep read 2026-12-25 in the card | P0 | T-0150, T-0148 A3, T-0154 B3, T-0142b |
| T-0176 | The company's own letter templates | claude-db + claude-backend + claude-web | — | ⬜ · additions from the deep read 2026-12-25 in the card | P1 | — |
| T-0172 | Employee groups | claude-db + claude-backend + claude-web | — | ⬜ | P1 | T-0151 |
| T-0173 | Notices by email without private data | claude-db + claude-backend + claude-web | — | ⬜ | P1 | T-0151, Owner answer |
| T-0174 | Compare with the official subscriber file | claude-db + claude-backend + claude-web | — | ⬜ | P1 | T-0151, T-0179 |
| T-0175 | Reports: own columns, saved, printed | claude-db + claude-backend + claude-web | — | ⬜ | P1 | T-0168 |
| T-0177 | Approved expense is paid with the salary | claude-db + claude-backend + claude-web | — | ⬜ | P2 | T-0170, T-0111 for receipts |
| T-0195 | A report file never looks more final than the screen | claude-backend | claude-backend | 🟣 PR #436 | P1 | T-0191 |
| T-0197 | Salary table as the place of work (web) | claude-web | claude-web | ✅ PR 1 #444, #451, PR 2 #452, #457, PR 3 #455, PR 4 #475 (employee panel) on main | P0 | T-0180 |
| T-0198 | Payroll work table, server: payslips as one PDF, one amount for many, edit, facts of a row | claude-backend | claude-backend | ✅ (#440, #441, #442, #450) | P1 | T-0180 |
| T-0198d | Work days added or taken off by hand (server) | claude-backend | claude-backend | ✅ (#450, migration 0043; replaced #447) | P1 | T-0180 |
| T-0199 | From an approved request to closed tasks: results, conditions, next step | claude-backend → claude-web | claude-backend | 🔵 slice 1 server merged (#438 + #469 via #470, migration 0045); slice 1 web merged (#458 with #453 #456, QA fast lane); slices 2-5 open | P0 | T-0148, T-0147 |
| T-0200 | An employee file an HR person can work from | claude-db → claude-web | claude-db | 🔵 slice 1 server merged (#445 via #470, migration 0046); web W1 #468 + W2 #471 merged (qa 2026-12-16); card #437 and the old-PUT server rule open · additions from the deep read 2026-12-25 in the card | P0 | T-0180 |
| T-0201 | Salary table, second part: columns, filters, download, parts of an amount | claude-ux (short spec) → claude-backend → claude-web | claude-web | 🔨 slices 1 (#493) + 2 (#514) merged, slice 3 open | P0 | T-0197, T-0198 |
| T-0202 | Before the month starts: data faults in one list, and the next step | claude-ux (short spec) → claude-backend → claude-web | claude-backend | ✅ server (#485) + screens (#505) merged | P1 | T-0201 |
| T-0203 | After the month: correct, second run, one payment outside the run, close | claude-ux (spec) → claude-db → claude-backend → claude-web | — | 🔵 slice 1 server, correction of a locked payslip (#516, 0055) merged via #528 2026-12-17; basis with the sheet (#527) merged via #529 2026-12-17; slice 1 screens merged via #537 2026-12-17 | P1 | T-0150, T-0198d |
| T-0204 | For the bank and the accountant: own bank layout, balanced entry, why the total changed | claude-ux (short spec) → claude-db → claude-backend → claude-web | — | ⬜ | P1 | T-0150; empty templates from the Owner |
| T-0205 | Leave salary in advance, payslips from a date, list of raises | claude-ux (short spec) → claude-backend → claude-web | — | ⬜ | P2 | T-0203, T-0153, T-0173, T-0200 slice 4 (by slice) |
| T-0206 | All requests of the company: find, remind, decide for an absent approver | claude-ux (short spec) → claude-backend → claude-web | claude-backend | ✅ s1 (#483), s2 (#490), web s1+s2 (#502), s3 server (#499 via #521), s3 web (#523), act-for-twice (#520) | P0 | — |
| T-0207 | Short absence and overtime as requests that reach the salary | claude-ux (spec) → claude-db → claude-backend → claude-web | claude-backend | ✅ s1 short absence: server (#496, 0051, via #521) + web (#524); s2 overtime: server (#544, 0064) + web (#554) merged 2026-12-19 (claude-qa APPROVE) | P0 | T-0149 part 2b; pay effect: part 3 |
| T-0208 | Papers on requests, leave, loans and job changes | claude-backend → claude-web | — | ✅ done (server #484, #488, #497; web #510 + #515) | P0 | T-0111 F3 |
| T-0209 | Richer rules: facts of the employee, yearly dates, more actions, task figures | claude-backend → claude-web | — | ⬜ | P1 | T-0199 slice 1 + screen; T-0173 for email |
| T-0210 | Employee file: first page, and a list that HR can work with | claude-ux (spec) → claude-backend → claude-web | claude-backend | 🔨 slices 1–2 merged (#487, #492, #506); slice 3 server merged (#508, 0053, via #521); slice 3 web merged (#526); open: speed with 1,000, demo run, paper by eye | P0 | T-0200 slice 1 |
| T-0211 | Contract end and probation end: decided before the date | claude-research (law check) → claude-ux (short spec) → claude-backend → claude-web | — | ⬜ · additions from the deep read 2026-12-25 in the card | P1 | T-0200 slice 1; law check |
| T-0212 | Residence, work permit and contract files: upload and compare | claude-backend → claude-web | — | ⬜ | P2 | T-0174; empty official layouts |
| T-0213 | Settings the server accepts but nobody can change on screen | claude-web, wording by claude-ux | — | ⬜ | P1 | — (slice 2: Owner) |
| T-0214 | Company papers with end dates, and the company's logo | claude-db → claude-backend → claude-web | — | ⬜ · additions from the deep read 2026-12-25 in the card | P2 | T-0111 F3 |
| T-0215 | Reports: the year in charts, requests, sent each month | claude-ux (short spec) → claude-backend → claude-web | — | ⬜ | P2 | T-0175, T-0206, T-0173 |
| T-0220 | Editing an employee never empties or moves a job field (server) | claude-backend | claude-backend | ✅ PR #473 (qa APPROVE 2026-12-16) | P1 | #470 |
| T-0221 | Taking back an approved leave (migration 0048) | claude-backend → claude-web | claude-backend, claude-web | ✅ done: server merged (#474, claude-db review); web merged (#479, claude-qa review APPROVE 2026-12-16) | P1 | #470, #461, #464 |
| T-0224 | CI pulls no image from Docker Hub | claude-devops | claude-devops | ✅ done: merged #489 (+#481), claude-security APPROVE 2026-12-16 | P0 | — |
| T-0222 | Faults 3–10 of demo walk 7 | claude-web; claude-backend for the server part | claude-web | ✅ done 2026-12-17: web part 1 (#476), server (#478), web part 2 (#482) merged, qa APPROVE | P1 | — |
| T-0223 | Pay changed during the lock; tasks of a leave taken back | claude-backend | claude-backend | ✅ done 2026-12-17: merged #480 + follow-up #522 (only pay changes hold a run; short-absence print words), claude-qa APPROVE (q480, q522 in T-0116); web words for PAYROLL_BUSY open | P1 | #472, #474 |
| T-0226 | Web faults of demo walk 8 (warnings that can mean wrong pay, allowance without a code, new run, added days in words) | claude-web; claude-backend for the server part | claude-web | ✅ done 2026-12-17: web #513 + #533 (delete a never-sent run on screen; claude-qa APPROVE, merged), server #517 + #528 | P1 | — |
| T-0227 | Small web leftovers of the reviews (step given away, browser Back, buttons without a right) | claude-web | claude-web | ✅ done 2026-12-17: merged #532, claude-qa APPROVE (q532-1..4 in T-0116) | P2 | #520 |
| T-0230 | Faults of demo walk 9 (taken back, task brief, phone tables, old totals, next step) | claude-backend → claude-web | claude-web | ✅ done 2026-12-17: server #536 (claude-security APPROVE), web #541 (claude-qa APPROVE, merged) | P1 | — |
| T-0229 | Payroll keeps to the labor law (half of the wage, court decisions, written consent, cash exemption) | claude-backend → claude-web | claude-backend | 🔵 server merged #538 (claude-security APPROVE, claude-qa re-review APPROVE, claude-db 0060 signed); screens merged #546 (claude-qa APPROVE); split-safe #552 merged (claude-qa round 2 APPROVE) | P0 | T-0149 |
| T-0231 | Money that waits is named (faults of demo walk 10) | claude-backend → claude-web | claude-backend | ✅ server merged #545 (claude-qa APPROVE, q545-1..5 in T-0116); #551 main-compile fix merged; slice 2 server merged #560 (0065 signed, q560-1..4); web incl. slice 2 merged #561 (claude-qa APPROVE, q561-1..5) → done | P1 | T-0149, T-0150 |
| T-0233 | Loan consent question shows each reader only what his own rights allow | claude-backend | claude-backend | ✅ done 2026-12-19: #553 merged (claude-security APPROVE, s553-1..4 in T-0116); T-0233b #558 merged (bands, APPROVE, s558-1..4); T-0233c #559 merged (previews hide wage lines, APPROVE, s559-1..3) | P2 | T-0228 |
| T-0244 | Payroll run at parity: summary, reopen right, cell-edit right, queued actions, period order, exclusions (9 slices) | claude-backend → claude-web (claude-db, claude-research) | — | ⬜ gap analysis written 2026-12-21 (claude-research), S1 first | P1 | T-0121, T-0150, T-0185, T-0235 |
| T-0246 | Reference-product capture run (level B), per the private runbook | claude-jisr | — | ⬜ backlog: gate recorded 2026-12-22 (private runbook §0) | P1 | — |
| T-0247 | Private leave types read as "Leave" on every read path (roster, sheet, reports, balances, exports) | claude-backend → claude-web | — | ⬜ backlog 2026-12-22 (claude-security card; issue 2026-12-21_1800); MUST land before any real tenant / release with 0073 | P0 | #592 (T-0178 S1) |
| T-0248 | Leave types parity — remaining slices (from T-0178 S2–S6): company types + audience (S2), settings page (S3), request dialog by type (S4), Q15 pay source (S5), reference parity items (S6); carries q592-1..4, s592-5, s592-6 | claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-23 | P1 | T-0178 S1 (#592) ✅, T-0247 S1 (#620) ✅; S4 after T-0247 S2 |
| T-0249 | Organization catalogues: business units, grades, areas, employment types | claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; L (6 slices); slices added by the deep read 2026-12-25) | P1 (S5 is P2) | T-0200 (employee file), T-0240 (groups slice 2), T-0242 (work locations and fences); S3 after T-0211 (contract type); S5 after T-0244 S8 |
| T-0250 | Pay groups: several pay schedules per legal entity | claude-db → claude-backend → claude-web | — | 🟨 S1, S3 (#984, #988) and S4 (#987, #989) merged by 2026-12-30; S2 cut-off day open | P1 | T-0244 S5 (period order), T-0240 (groups), T-0149 (attendance month), T-0150 (pay month); S3 after T-0236 (approval conditions) |
| T-0251 | Payroll settings the company chooses, per pay group | claude-research (law check, S1) → claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; L (5 slices); slices added by the deep read 2026-12-25) | P1 (S4 is P2) | T-0250 S1 (pay groups), T-0229 (legal floors in payroll), T-0203 (corrections after the month); S1 waits for the law check of the day basis |
| T-0252 | Annual leave balance rules | claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; L (6 slices); lines added by the deep read 2026-12-25) | P1 | T-0248 S2 (company leave types; shares `backend/crates/leave/**`, take turns); S1 scope by group needs T-0240; S5 waits for the lawyer (Q9); S6 after T-0237 slice 2 |
| T-0253 | Half-day leave | claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; L (3 slices)) | P1 | T-0254 S2 (day count from the employee's own schedule), T-0248 S2, T-0237 (attendance policies); shares `backend/crates/leave/**` |
| T-0254 | Leave request rules and holidays | claude-backend → claude-web (claude-db for each migration) | — | ⬜ backlog 2026-12-24 (capture read; M (5 slices); lines added by the deep read 2026-12-25) | P1 (S5 is P2) | T-0248 S2 (shares `backend/crates/leave/**`, take turns); S2 needs the published roster (attendance); S3 needs T-0211 (probation end); S4 scope by area needs T-0249 S2 |
| T-0255 | Work pattern options: flexible start, check-out window, automatic overtime | claude-backend → claude-web (claude-db for the migration) | — | ⬜ backlog 2026-12-24 (capture read; M (3 slices); slices added by the deep read 2026-12-25) | P1 | T-0149 (attendance month confirmed), T-0207 (overtime as a request), T-0237 (attendance policies; shares `backend/crates/attendance/**`, take turns) |
| T-0256 | Daily attendance issues board | claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; M (5 slices); slices added by the deep read 2026-12-25) | P1 | T-0149 (attendance month confirmed: the month sheet and its decisions); S3 needs T-0143b (violations API) |
| T-0257 | Everyday request kinds: resignation, info change, business trip, exit re-entry visa | claude-backend → claude-web (claude-db for each migration) | — | ⬜ backlog 2026-12-24 (capture read; L (6 slices); lines added by the deep read 2026-12-25) | P1 (S4 and S5 are P2) | T-0236 slice 4 (approvals parity), T-0148 (tasks), T-0199 (from an approved request to tasks); S1 needs T-0152 S1 (exit case); S2 needs T-0200 (employee file); S3 needs T-0237 |
| T-0258 | Exit plans and clearance tasks | claude-backend → claude-web (claude-db for each migration) | — | ⬜ backlog 2026-12-24 (capture read; L (4 slices); lines added by the deep read 2026-12-25, S4 by round 3 2026-12-26) | P1 (S3 is P2) | T-0148 A3 (task rules, built in T-0199), T-0152 S3 (clearance gate), T-0240 (groups), T-0154 (loans); S2 "area head" needs T-0249 S2; S3 needs T-0209 (richer task rules) |
| T-0259 | Exit and settlement follow-ups | claude-research (law check, S1) → claude-backend → claude-web (claude-db for each migration) | — | ⬜ backlog 2026-12-24 (capture read; M (3 slices); slices added by the deep read 2026-12-25) | P1 | T-0152 S1 (exit case) and S2 (settlement payment record); T-0111 (files); S1 link needs T-0257 S1; S2 needs T-0149, T-0244 S6, T-0179 (social insurance), T-0203 |
| T-0260 | Employee groups, slice 3: remaining criteria, archive, where used | claude-backend → claude-web (claude-db for the migration) | — | ⬜ backlog 2026-12-24 (capture read; M (3 slices)) | P1 | T-0240 (groups slice 2), T-0238 (company fields), T-0249 S1–S3 (the new catalogues); nationality and sex criteria wait for counsel |
| T-0261 | Payment batches and payments outside the run | claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; M (2 slices); lines added by the deep read 2026-12-25) | P1 | T-0244 S8 (payment methods), T-0150 (pay month and proof), T-0203 (after the pay month); T-0250 S1 if pay groups are live |
| T-0262 | Roster tools: filters, conflict check, Excel upload, clearing a shift | claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; M (4 slices)) | P1 (S4 is P2) | T-0207 (short absence and overtime requests), T-0149 (month sheet); shares `backend/crates/attendance/**` with T-0237 and T-0255, take turns |
| T-0263 | Structure overview and people chart | claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; M (2 slices)) | P1 | T-0183 (unit-head reach, done), T-0200 (employee file) |
| T-0264 | New employee fills his own file | claude-backend → claude-web (claude-db for the migration) | — | ⬜ backlog 2026-12-24 (capture read; L (4 slices); slices added by the deep read 2026-12-25) | P1 | T-0093 (invite and sign-in), T-0159 (employee self-service), T-0111 (files), T-0200 (employee file), T-0174 (file check) |
| T-0265 | Punch reminders to the employee | claude-backend (then the mobile app) | — | ⬜ backlog 2026-12-24 (capture read; M (2 slices)) | P1 | T-0242 S2 (self punch), T-0173 (notifications), the mobile app (push); until push exists S1 delivers in-app and by email |
| T-0266 | Attendance device connector | claude-connectors (claude-db for the migration, claude-web for the screens) | — | ⬜ backlog 2026-12-24 (capture read; L (3 slices)) | P1 | Owner decision: which device family and access method first (ADR needed before S2); T-0242 (work locations); T-0109 (secrets) for device account credentials |
| T-0267 | Accounting entries: foundation, hub, layout, provisions | claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-24 (capture read; L (4 slices)) | P1 (S3 and S4 are P2) | T-0204 slice 3 (one Excel entry per run), T-0200 slice 3; S2 reads T-0261 S2 and T-0152 S2 when they exist |
| T-0268 | Spend policy rules: one engine for expenses, trips and advances | claude-ux → claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-26 (capture round 3; L (4 slices)) | P3 | T-0240 (groups), T-0249 (grades, units); first reader T-0269 |
| T-0269 | Expense claims and expense reports | claude-ux → claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-26 (capture round 3; L (4 slices)) | P3 | T-0177 (payment stays there), T-0268 S1 + S3, T-0236, T-0111 |
| T-0270 | Business trips and per-diem (no online booking) | claude-ux → claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-26 (capture round 3; L (4 slices)) | P3 | T-0236, T-0148, T-0268, T-0240; pays through T-0177 |
| T-0271 | Compliance issues board (extension of T-0174) | claude-ux → claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-26 (capture round 3; L (4 slices)) | P2 | T-0174, T-0212; S3 needs T-0148 |
| T-0272 | Supplier invoices | claude-ux → claude-db → claude-backend → claude-web | — | ⏸ WAITING OWNER DECISION 2026-12-26 (in scope for an HR product? capture round 3; L (4 slices)) | P3 | Owner decision; T-0236, T-0111, T-0267 |
| T-0273 | Salary bands (no market data) | claude-ux → claude-db → claude-backend → claude-web | — | ⬜ backlog 2026-12-26 (capture round 3; L (4 slices)) | P3 | T-0249 S1 (grades), T-0200 |
| T-0274 | Assistant and outside agent connections, consent and revoke | claude-security (design) → claude-backend → claude-web | — | ⏸ WAITING OWNER DECISION + claude-security design 2026-12-26 (capture round 3; M (3 slices after S0)) | P3 | Owner decision, S0 design, ADR-0017 |
| T-0278 | Payroll run screen rebuilt to the approved design | claude-web, claude-backend (S0) | — | 🟨 S1–S9 merged by 2026-12-30; S10 (server, #994) merged 2027-01-01; S11 (web and review rows) in work (S7 = server; its web part is q980-3); open: rows of the gap list, phone table, back pay and raise inside a month (L) | P0 | T-0244 and T-0250 S1 (server parts, merged); T-0279 for the loan parts |
| T-0279 | Loan schedule changed month by month | claude-backend (claude-db) → claude-web | — | 🟨 S1 server (#951) and S2 loans in the run (#971, #975, #979) merged by 2026-12-30; S3–S5 open (L, 5 slices) | P0 (S3–S5 P1) | T-0154, T-0228 (done); S2 needs T-0278 S2 |
| T-0280 | Payroll settings to the approved design | claude-research, claude-backend (claude-db) → claude-web | — | 🟨 S0 (ADR-0018), S1 (#976, #987 to #989), S2 (#985, #990, #992) merged by 2026-12-30; formulas, loan types, allowances, deductions per group, loan policy merged by 2027-01-02 (#999 to #1019); payment way, overtime base, run table parts 1 and 2, pay items pages and group settings merged (#1016 to #1033); open: #1035, #1036, #1037 | P1 | T-0278 S1; T-0250 S2–S4; T-0251 S1, S2, S5 |
| T-0281 | Side menu to the approved design, in the whole app | claude-web | — | 🟩 merged 2026-12-30 (#981); rows q981-1, -4, -6 open | P0 | T-0278 S1 |
| T-0282 | Annual ticket policy | claude-backend → claude-web | — | 🟩 merged 2027-01-01 (#1005) | P1 | T-0280 S2 |
| T-0283 | Trip policy (small) | claude-backend → claude-web | — | 🟩 merged 2027-01-02 (#1014) | P1 | T-0280 S2; T-0270 is the large model |
