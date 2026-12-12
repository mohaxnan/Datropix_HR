# T-0132 — Complete the one-command demo for the real-person test (UAT D1–D4, D6)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (UAT support for T-0115) |
| Deliverable | UAT findings D1, D2, D3, D4, D6 (`ai-workspace/uat/05_ops-findings.md`) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0115 (demo-up, UAT pack PR #333 merged) |
| Reviewer | claude-qa (fast lane, one round) + area sign-off claude-backend (backend/bins/api, crates/leave demo) |
| Branch | task/T-0132-demo-complete-v2 (new from origin/main per claude-orch; the old task/T-0132-demo-complete is abandoned) |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
`scripts/demo-up` gives a tester a demo where every role can do its job: all permissions granted from the code
registry, the worker running, six separate people, a locked payroll month with payslips and an open draft month.

## Scope
- In: D1 roles from the registry + CI test; D2 worker in demo-up/down with WEB_ORIGIN; D3 locked previous month +
  current-month draft through the real services; D4 six users with Keycloak logins (passwords only in the gitignored
  `.env`); D6 demo README; UAT 01 start guide + ⚠️ marks + 05 status.
- Out: D5 (claude-web, EOS custody warning UI). Running the demo live (Docker Desktop off this session).

## Files / areas locked
- scripts/demo-up.sh, scripts/demo-down.sh
- infra/docker/demo/** (seed.sql, keycloak-setup.mjs, README.md, tests/static.test.mjs)
- backend/bins/api/src/demo.rs (new), backend/bins/api/src/lib.rs (one `pub mod demo;`), backend/bins/api/Cargo.toml
  (chrono + sqlx moved from dev-deps to deps; no new package, Cargo.lock unchanged)
- backend/bins/api/src/bin/demo-seed-access.rs (new), demo-seed-payroll-lock.rs (new), demo-seed-leave.rs
- backend/bins/api/tests/demo_seed.rs (new)
- backend/crates/leave/src/demo.rs (optional `manager_user` parameter only)
- ai-workspace/uat/01_start-guide.md, 02_*, 03_*, 05_ops-findings.md

## Acceptance criteria
- [x] D1: demo roles = `access::roles::sync_system_roles(PERMISSION_REGISTRY)` + `payroll_officer` (every registered
  `payroll.*` code); no permission list in seed.sql. Future modules (0027 notifications, 0028 reports) are included
  the day they are registered in `routes::PERMISSION_REGISTRY`.
- [x] D1 test: `backend/bins/api/tests/demo_seed.rs` fails if any code of the real catalog (all migrations) reaches no
  demo user; unit tests in `api::demo` check the plan against the registry; the seed step itself also refuses.
- [x] D2: demo-up builds `-p worker --bin worker`, starts it (role app_worker, `WEB_ORIGIN`, pid/log in `.state/`)
  BEFORE the seeds; demo-down stops it.
- [x] D3: `demo-seed-payroll-lock`: previous month runs (incl. employee.demo's legal entity) calculated → reviewed by
  payroll.demo → approved by tenant.admin through `approvals::requests::decide` → applied by the worker → locked by
  payroll.demo; current month: one DRAFT. No SQL status bypass.
- [x] D4: tenant.admin (owner), hr.demo (hr_admin), payroll.demo (hr_officer + payroll_officer), manager.demo
  (manager TEAM, linked to EMP-0001 = everyone's direct manager), employee.demo, employee2.demo — Keycloak users;
  passwords generated into `infra/docker/demo/.env` only; never printed.
- [x] Safety guard: every seed bin refuses unless `APP_ENV=local` (static test checks each bin called by demo-up).
- [x] D6: README corrected (web sign-in works; CSP note kept); users table; worker row; troubleshooting.
- [x] UAT 01 + 02 + 03 marks: fixed items → ✅ (T-0132); 05 has a status section.
- [x] CI green on the PR (rust incl. `demo_seed` test, node static test, `bash -n`) — run 48994357290, all jobs pass.
- [ ] First live run on a machine with Docker (claude-qa or Owner): `demo-down` + `demo-up`, then sign in as each user.

## Evidence (filled by owner before moving to review/)
- `node --test infra/docker/demo/tests/static.test.mjs` → 11/11 pass (4 new: no hand-kept list, six users consistent
  across Keycloak/seed.sql/api::demo, worker start/stop, every seed bin built + APP_ENV guard).
- `node --check infra/docker/demo/keycloak-setup.mjs` → OK. `rustfmt --edition 2024` on all changed .rs files.
- NOT verified locally (Owner rule: no local cargo builds, 8 GB RAM; Docker off): Rust compile/clippy/tests and a live
  demo run → CI + the first live run.
- PR #339; CI run 48994357290 green (rust 9m24s incl. `demo_seed`, node, contract, isolation, guards). Two real
  bugs the new test caught on the way: ambiguous column (42702) in the payroll-officer grant; app_user cannot read the
  global catalog (42501) → `unreachable_codes` now takes the codes.
- Found: platform codes are in no migration → issue `reports/issues/2026-12-12_2359_platform-permission-codes-missing-from-migrations.md`.

## Decisions (sensible defaults, fast lane)
- Payroll officer = default `hr_officer` + a custom `payroll_officer` role derived from the payroll module codes
  (no default role is "payroll only"; hr_admin would blur HR vs payroll).
- tenant.admin has no employee record; manager.demo takes EMP-0001 (top), so the owner never approves step 1.
- An employee's letter is approved by hr.demo (letters chain = hr_admin); a letter/violation HR files is approved by the
  owner (engine fallback when the requester is the only hr_admin).
- D3 "keep a CALCULATED run" from 05 replaced by this month's DRAFT (brief).

## Log
- 2026-12-12 claude-devops: card created + claimed (brief from claude-orch), built, PR #339, CI green, card → review.
