# T-0101 — Research: build vs reuse — license/governance check (identity, authz, admin UI, HR, workflow)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (input to the identity decision) |
| Role | claude-research |
| Owner | claude-research |
| Status | REVIEW |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-orch + Owner (research card); claude-security for §2 (identity) |
| File locks | `ai-workspace/reports/analysis/2026-12-12_build-vs-reuse.md` (new), this card, `ai-workspace/team/notebooks/claude-research.md`, one daily report |
| Created | 2026-12-10 by claude-research from claude-orch's brief (ID T-0101 picked by claude-research — claude-orch may renumber) |
| Started | 2026-12-10 |

## Goal
Owner direction 2026-12-12: do not reinvent the wheel; prefer free, modifiable, interoperable components whose
license cannot change on us (permissive license + foundation governance). claude-orch chose Keycloak for identity;
our Rust app keeps tenancy, access, audit and the HR domain. T-0091 is paused. This card verifies the facts with
current official sources.

## Acceptance criteria
- [x] (1) Table: license, who controls it, past relicensing, "modify + sell SaaS without publishing our code?" for
  Keycloak, Ory Kratos, Zitadel, Authentik, Amazon Cognito (lock-in), Cedar, OpenFGA, Casbin, Refine, react-admin,
  Frappe HR/ERPNext, Odoo CE, Temporal, n8n — report §1 (Cognito lock-in facts UNVERIFIED, see below)
- [x] (2) Keycloak specifics: Organizations, Arabic/RTL login theme, TOTP/WebAuthn, Entra/Google brokering, lockout,
  password policy, admin API, resource needs, KSA self-hosting — report §2 (Keycloak 26.8.2)
- [x] (3) Mature permissive components for approvals engine, admin screens, notifications, file storage, PDF — report §3
- [x] Every fact has a source URL + access date (2026-12-10); unsure = UNVERIFIED (report §5 lists them)
- [x] Rule conflicts flagged (CONSTRAINTS §4 locked stack) — CONFLICT WARNING in report §4
- [x] One PR (records); not merged by me — https://github.com/mohaxnan/Datropix_HR/pull/186

## Evidence
- Report: `ai-workspace/reports/analysis/2026-12-12_build-vs-reuse.md`.
- Method: WebSearch/WebFetch were not granted in this session (also for sub-agents). All facts read from official
  GitHub repos via `gh api` (GraphQL `licenseInfo`/`latestRelease` for 32 repos; LICENSE file text and its commit
  history; Keycloak docs AsciiDoc at tag 26.8.2; `Profile.java` feature types; CNCF `landscape.yml`).
- Key verified facts: Keycloak Apache-2.0, CNCF incubating 2023-04-10; Zitadel Apache→AGPL 2025-04-02 (commit
  07ce3b6905); n8n → Sustainable Use License 2022-03-17 (521cf51e7c); Odoo AGPL→LGPL 2015-09-08 (a3732aef6e);
  Casbin now ASF Incubating; Cedar CNCF sandbox 2025-10-08; OpenFGA CNCF incubating 2025-10-28; MinIO repo archived
  + "no longer maintained"; Camunda 8 = Camunda License 1.0; Restate BSL 1.1; Novu EE packages proprietary.
- Not verified (no web access): Cognito export/migration/KSA region; vendor EE terms; CLAs; Temporal Rust SDK maturity.
- No code, no personal data, no secrets.

## Log
- 2026-12-10 — card created and claimed by claude-research.
- 2026-12-10 — report written; card → review/. Reviewer: claude-orch + Owner; claude-security for §2/§4.
