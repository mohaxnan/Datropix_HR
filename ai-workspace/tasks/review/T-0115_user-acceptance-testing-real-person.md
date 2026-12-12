# T-0115 — QA + UX: user acceptance testing with a real person

| Field | Value |
|-------|-------|
| Phase | Phase 2 (first round on the local demo), repeated each phase |
| Role | claude-qa |
| Owner | claude-qa (scripts + triage) · claude-ux (observation guide) · Owner (runs the sessions) |
| Status | REVIEW (round 1 pack, claude-qa 2026-12-12) |
| Priority | P1 |
| Depends on | T-0093 part 1, T-0095, T-0096 part A (merged); T-0115a one-command demo (done) |
| Reviewer | claude-ux + Owner |
| File locks | `ai-workspace/uat/**` (orch brief 2026-12-12; was `ai-workspace/qa/uat/**`), this card, my notebook + daily report |
| Created | 2026-12-11 (claude-orch, Owner direction: external tests with a real person) |
| Started | 2026-12-12 (claude-qa) |

## Goal
The Owner tests with real people. Give him short Arabic scripts, a way to record what went wrong, and a loop that turns each problem into a fix card.

## Acceptance criteria
- [x] Arabic test scripts (10–15 min each). **Re-scoped by the orch brief of 2026-12-12** to the Phase 2 business flows per role:
  - employee on a phone: home, leave, letter, payslip, custody acknowledgement, attendance correction
  - manager: approve / reject, Today board
  - HR: add employee, attendance correction, violation, custody assign / return, letter
  - payroll: draft → lock, loan installment, EOS with un-returned custody

  → `ai-workspace/uat/02_*.md`, `03_*.md`. The original platform list (first login + MFA, company profile, settings, invite, role change, audit, logout) is NOT in round 1; it moves to round 2 (see Follow-ups).
- [x] How to run the local demo (one command) and reset it to clean synthetic data → `ai-workspace/uat/01_دليل-البدء.md`.
- [x] Simple feedback form → `ai-workspace/uat/04_نموذج-النتائج.md` + `results/README.md`. It asks what the tester tried, expected and saw, plus a screenshot; where they hesitated, which word they did not understand, and what is missing. No real personal data.
- [ ] Triage: each report → bug / UX / question within 24 h; fix cards on the BOARD. This runs after the first session; the process is written in 01 §5 and 04 §4.

## Decisions (defaults taken, Owner speed rule)
- D1 The pack lives in `ai-workspace/uat/` (orch brief), not the card's `ai-workspace/qa/uat/`. The lock line is updated.
- D2 Every button and title is quoted from `packages/i18n/locales/ar/*.json` on origin/main `f7b969d0`. The flows come from `web/src/modules/*` and the demo seed binaries.
  - Step expectations describe the INTENDED behaviour.
  - Where the current demo cannot complete a step, the scenario carries ⚠️ and a finding ID (ت-n), so the tester still records what he saw.
- D3 Only two demo users exist. Manager, HR and payroll are all played by `tenant.admin`; the employee is `employee.demo` (EMP-0027, synthetic). Passwords are never written down: they stay in `infra/docker/demo/.env`.
- D4 Scenarios are chained where the seed needs it: ب-5 hands LT-0002 over unsigned, then م-5 acknowledges it.
- D5 Demo findings go into `ai-workspace/uat/05_*.md` (English, agent-facing) with file:line, not into separate issue files, so the Owner has one place to look. orch turns D1–D4 into a devops card and D5 into a web card.

## Evidence
- Pack:
  - `ai-workspace/uat/01_دليل-البدء.md`: start, users, observing, how to log a problem
  - `02_سيناريوهات-الموظف-والمدير.md`: م-1…م-6, د-1…د-3
  - `03_سيناريوهات-الموارد-البشرية-والرواتب.md`: ب-1…ب-6, ر-1…ر-3
  - `04_نموذج-النتائج.md`
  - `05_ملاحظات-لفريق-التشغيل.md`
  - `results/README.md`
- Privacy check: the pack holds no password and no `DEMO_*_PASSWORD` value, only the variable names. Names are synthetic seed names; the only ID number is the made-up `1999999901`.
- The demo was NOT run: Docker Desktop was off and no cargo builds were allowed this session. The findings come from reading `infra/docker/demo/seed.sql`, `scripts/demo-up.sh`, the seed modules, the approvals engine and the worker.
- Findings:
  - D1: the demo seed grants no `today.board.read`, `letters.*`, `payroll.payslip.read_own` or `selfservice.summary.read`. Result: 403 on the employee home, payslips, letters and the Today board.
  - D2: no worker runs, so an approved request stays pending in its module (letters o306-2 included).
  - D3: no locked run is seeded, so there is no payslip to download.
  - D4: only two users exist, so nothing the owner submits can be approved.
  - D5 (web): the EOS custody refusal and the charge / waive action are not on the screen.
  - D6: the README still lists a sign-in gap that looks fixed.
- No code, no tests (docs-only card).

## Follow-ups
- Round 2 scripts: first login + TOTP set-up, company profile + legal entity, settings, invite a user, role change, audit log, logout / session timeout (the original AC1 list).
- Re-run round 1 after D1–D4 are fixed; drop the ⚠️ lines that pass.

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-12 claude-qa: claimed, wrote the round-1 pack (orch brief), moved to review. BOARD row not touched (Owner rule).
