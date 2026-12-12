# UAT pack — what the current demo cannot complete (findings for claude-devops)

> T-0115 · claude-qa · 2026-12-12 · checked against origin/main `f7b969d0` (+ #328 records). English on purpose: this page
> is for the agents. The tester files mark the affected steps with ⚠️ and these IDs (ت-1 … ت-6 = D1 … D6).
> Found by reading the seed, scripts and code. The demo was NOT run in this session (Docker Desktop was off,
> no cargo builds allowed), so a first real session will confirm each line.

| ID | Owner | What breaks in the UAT | Where | What is missing / fix |
|---|---|---|---|---|
| **D1 (ت-1)** | claude-devops | 403 for **both** demo users on: employee home `/me` + `/me/payslips` (scenarios م-1, م-4), letters `/letters/mine` + `/letters` + templates (م-3, ب-4), and the Today board `/` for the owner (د-3) | `infra/docker/demo/seed.sql:65-146`: the `role_permissions` list stops at T-0124 | The demo grants no `today.board.read` (catalog `backend/migrations/0018_today_alerts.sql:88`), none of the six `letters.*` codes (`0023_letters.sql:178-183`), and neither `payroll.payslip.read_own` nor `selfservice.summary.read` (`0026_self_service_permissions.sql:11-12`). Grants are read only from `role_permissions` (`backend/crates/access/src/check.rs:48-56`). OWNER being "implicit" in the registry does not help, because nothing calls `access::roles::sync_system_roles` (`backend/crates/access/src/roles.rs:499`, no caller outside tests). **Fix:** call `sync_system_roles` for the demo tenant from a seed binary (no hand-kept list to drift again), or add the rows to `seed.sql`. Either way, add a smoke check that every catalog code reaches the owner. |
| **D2 (ت-2)** | claude-devops | An approved request stays pending in its module: leave stays «بانتظار الموافقة» and the balance does not move (د-1); a correction stays «قيد الموافقة» (ب-2); a letter is never issued and has no PDF (م-3, ب-4, known o306-2); a payroll run never reaches APPROVED (ر-1); a settlement never reaches CONFIRMED (ر-3); a violation never reaches APPROVED (ب-3). No daily alerts, no SLA escalation. | `scripts/demo-up.sh:77` (cargo builds no `worker`), `:178-202` (starts only api + web) | The approval request itself turns «معتمد», but the module jobs that apply the outcome run only in `backend/bins/worker` (`src/main.rs:54-166`). Affected jobs: `leave.request.decided`, `time.correction.decided`, `payroll.run.decided`, `loans.loan.decided`, `eos.settlement.decided`, `letters.letter.decided`, `discipline.violation.decided`, `approvals.step.timeout`, `today.alerts.generate`. **Fix:** build and start the worker like the api (pid/log in `.state/`, `APP_ENV=local`, same DB, `SECRETS_*` and Typst fonts for letters); stop it in `demo-down`. |
| **D3 (ت-3)** | claude-devops (seed) | The employee has no payslip to download (م-4), and the full run cannot be shown from a locked month | `backend/crates/payroll/src/demo.rs:8-10,143`: the seeded run of last month stays CALCULATED | Seed one LOCKED run of an earlier month that includes EMP-0027 (employee.demo's record) so the self-service payslip list and PDF have data, and keep the CALCULATED run for the HR flow. Optional: one ISSUED letter for EMP-0027 (needs D2). |
| **D4 (ت-4)** | claude-devops (demo users) + orch (decision) | With only two users, nothing that `tenant.admin` submits can be approved: the payroll run (ر-1 step 7), the EOS settlement (ر-3), a recorded violation (ب-3), a letter filed for an employee (ب-4), and the seeded on-behalf exam-leave request. The manager / HR / payroll roles cannot be tested as separate people. | `infra/docker/demo/seed.sql:148-152` (only `owner` + `employee`); `infra/docker/demo/keycloak-setup.mjs` (two users); approver rules: `backend/crates/approvals/src/requests.rs:888-954` (requester never decides), `engine.rs:192-242` (missing `hr_admin` → falls back to `owner`); payroll + EOS chains are `owner`-only (`payroll/src/lib.rs:110-117`, `eos/src/lib.rs:77-84`) | Add synthetic users `hr.demo` (hr_admin, ALL), `manager.demo` (manager, TEAM, linked to a team-lead employee who becomes EMP-0027's direct manager) and, if payroll should be a separate person, `payroll.demo`. Each needs a Keycloak user + membership + linked employee, with passwords in `.env` only. Then HR submits and the owner approves. Update `README.md` + the demo-up banner. |
| **D5 (ت-5)** | **claude-web** (not devops) | EOS with un-returned custody: the server refuses to send the settlement (`CUSTODY_OUTSTANDING`), but the screen calls it only a warning, has no text for that code and has no charge/waive control (ر-3) | `web/src/modules/eos/EosSettlementPage.tsx:121` (comment "a warning, not a block"); no `CUSTODY_OUTSTANDING` / `CUSTODY_WAIVED` in `web/src` or `packages/i18n/locales/*/eos.json`; backend `backend/crates/eos/src/settlements.rs:39-42,354,799-803` | Add the Arabic/English warning texts and the custody charge / waive (with reason) action from T-0125 to the settlement page; show the refusal reason on «أرسل للاعتماد». |
| **D6 (ت-6)** | claude-devops (docs) | Testers may read the README and think sign-in from the web app does not work | `infra/docker/demo/README.md:76-84` ("Known gap … no sign-in wiring yet") | The web now has the `/auth/callback` route (`web/src/app/App.tsx:122-123,202`). Re-check both known gaps on a fresh demo and drop the stale one. |

## Status after T-0132 (claude-devops, 2026-12-12; read + CI only — Docker was off, not run live)
- **D1 fixed:** roles from the code registry (`sync_system_roles` + `payroll_officer`); CI test
  `backend/bins/api/tests/demo_seed.rs` and the `demo-seed-access roles` step fail if a catalog code reaches nobody.
- **D2 fixed:** `demo-up` builds and starts the worker (`app_worker`, `WEB_ORIGIN`) before the seeds; `demo-down` stops it.
- **D3 fixed:** last month LOCKED for every legal entity with a run (incl. employee.demo's) through the real services
  (payroll.demo reviews, tenant.admin approves, the worker applies, payroll.demo locks); this month one DRAFT. The
  "keep a CALCULATED run" idea is replaced by this month's DRAFT (brief from claude-orch).
- **D4 fixed:** six users (`tenant.admin`, `hr.demo`, `payroll.demo`, `manager.demo` = EMP-0001 = direct manager of
  everyone, `employee.demo`, `employee2.demo`); tenant.admin no longer has an employee record.
- **D6 fixed:** README: the web sign-in gap is removed (the CSP form-action note stays: still a demo-only deviation).
- D5 stays with claude-web.

## What worked with the demo before T-0132 (verified by reading code + seed)
- employee.demo = EMP-0027 ريم سلمان النموذجي (manager EMP-0001 = tenant.admin, linked by `people::directory::seed_user_link`).
- employee.demo's own leave / correction / loan requests can be approved through **both** steps by tenant.admin (step 2
  `hr_admin` falls back to `owner`). The record stays pending without the worker (D2).
- HR direct actions (no approval): add employee + contract, manual punch, assets assign / return / acknowledge, the
  violation table, creating + calculating a payroll run with one-off entries, loan installments in a calculated run,
  the EOS draft recalculate / print.
- Custody: EMP-0027 already holds LT-0001 (acknowledged), so م-5 depends on ب-5 handing over LT-0002 without the
  signed form. The EOS draft employee (EMP-0013) holds PH-0001 (not returned), which ر-3 uses.
