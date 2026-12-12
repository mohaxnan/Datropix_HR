# T-0120 — Attendance v1 (module `time`: shifts, punches + biometric CSV import, daily attendance, monthly summary, corrections)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (time), built on Phase 2 approvals + people, next to T-0118 leave |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0113 (approvals, merged #269), T-0117 (people, merged #265), T-0118 (leave, merged #275) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0019 + registries), claude-devops (demo seed lines, demo-up step, restore-drill seed) |
| File locks | `backend/crates/attendance/**` (new), `backend/migrations/0019_time_attendance.sql` (renumbered from 0018 after T-0119 merged) + `AREA.md` row, `backend/crates/leave/{Cargo.toml,src/lib.rs,src/calendar.rs,tests/leave_db.rs}` (calendar port impl), `backend/crates/people/src/directory.rs` (3 read helpers), `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/routes/time.rs,src/bin/demo-seed-time.rs,tests/permission_matrix.rs}`, `backend/bins/worker/{Cargo.toml,src/main.rs}`, `backend/Cargo.toml` + `Cargo.lock` (+`csv`), `contracts/openapi.yaml` (time block + tag) + generated client, registries (`backend/crates/db/tests/common`, `tests/isolation`, restore-drill seed), demo seed (`infra/docker/demo/seed.sql` role lines, `scripts/demo-up.sh` one step) |
| Created | 2026-12-11 (claude-backend, on Owner/orch instruction "ATTENDANCE v1") |
| Started | 2026-12-11 (claude-backend) |

## Goal
Attendance v1 end to end: shifts per company (start / end, grace minutes, weekly work days), shift assignment per
employee or org unit, punch records (manual entry by HR + CSV import in the common biometric export format:
employee code, timestamp, in/out), daily attendance computation (present / late minutes / early leave / absent / on
leave from the leave module / weekend / holiday), monthly summary per employee, corrections through the approvals
engine (request type `attendance_correction`). Contract-first `/v1/time/*`. Demo seed: one month of synthetic punches
for the 40 employees.

## Acceptance criteria
- [x] Migration 0018: tenant tables `time_shifts`, `time_shift_assignments`, `time_punches`, `time_corrections`
      (RLS + FORCE, composite FKs, column grants, status trigger), permission catalog `time.*`.
- [x] Shifts: create / update (one default per company, overnight shifts), assignment to an employee OR an org unit
      (sub-units inherit; employee > unit > parent unit > default; latest `effective_from` wins).
- [x] Punches: manual entry (HR, scope on the employee, 409 duplicate, no future), CSV import (header optional,
      `,` `;` TAB, date+time in one or two columns, IN/OUT/0/1/C-In…; bad lines reported by line + code only; scope
      per employee; re-import adds nothing), list per employee + range (paged).
- [x] Daily computation: present, late (beyond grace = full minutes), early leave, worked minutes, missing punch,
      absent, weekend (shift work days), holiday + on leave (leave module through a port), not employed, not scheduled.
- [x] Monthly summary per employee, filtered by the caller's scope, paged.
- [x] Corrections: submit (self / on behalf) = correction row + approvals request in ONE transaction; worker job
      `time.correction.decided` (idempotent); an APPROVED correction replaces that side of the day's punches.
- [x] API `/v1/time/*` (10 paths, 14 operations) contract-first; generated client; permission matrix rows.
- [x] Tests: unit (day arithmetic, CSV parser, shift resolution, month parse) + DB (end to end + scope + isolation),
      leave calendar DB test; isolation + db registries.
- [x] Demo seed: shifts, one month of punches for the 40 employees, a pending correction; demo-up step.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 Crate name `attendance` (the crates.io `time` crate is already in Cargo.lock); module code, permission prefix,
  API path and approvals module stay `time` (module-boundaries.md).
- D2 Times of day are local Saudi time, fixed UTC+03:00 (no DST). The tenant `timezone` setting is not read yet.
- D3 Daily attendance and the summary are COMPUTED on read (no attendance-day table); days only up to YESTERDAY
  (today is still running). Payroll can call the same `report::compute` later.
- D4 Late / early leave: within the grace = 0; beyond it the FULL minutes from the shift start / to the shift end.
- D5 Shifts are edited in place (past days recompute with the current shift); versioned shifts → backlog.
- D6 Correction chain default: direct manager (SLA 2 days, escalate) → `hr_admin`. One PENDING per employee + day.
- D7 Leave and holidays come through the `attendance::AbsenceCalendar` port implemented by `leave::calendar`
  (leave depends on time, not the reverse — module-boundaries table). Status precedence: not employed → holiday →
  leave → no shift → weekend → absent / present.
- D8 Punch window: 4 h before the shift start to 8 h after its end (max 20 h after the start); first IN = check-in,
  last OUT after it = check-out; devices that label every punch alike still give first / last.
- D9 Punches are append-only (no delete endpoint): a wrong punch is overridden by a correction.
- D10 A company without shifts gets a DEFAULT shift on first use (08:00–17:00, 15 min grace, the company's working
  days from `work.weekend_days`).
- D11 Import body = JSON `{csv: "<text>"}` (no multipart extractor in the api yet), ≤ 1.5 M chars / 20 000 lines.

## Evidence (2026-12-11, own Postgres 17.6 container `backend-t0120-pg` on 127.0.0.1:55520)
- `cargo fmt --all` (backend + tests/isolation) applied; `cargo clippy --workspace --all-targets --all-features -- -D warnings` → 0 warnings.
- `cargo test --workspace --no-fail-fast -- --test-threads=3` → all green on the first run (79 test binaries, 0 failed).
  attendance: 16 unit (day arithmetic incl. grace / overnight window / devices labelling alike / correction,
  CSV parser incl. header + separators + bad lines without content, shift resolution employee > unit > default,
  month parse, permissions, default chain) + 1 DB end to end (`punches_become_days_and_a_correction_runs_through_approvals`:
  import 9 valid / 2 bad / re-import 0 new, manual + duplicate 409 + future 400, 10 computed days, leave + holiday,
  org-unit EARLY shift, scope 403s, days up to yesterday, correction manager → HR → worker → APPROVED and the day
  corrected, summary per scope, cross-tenant 404 / unknown employee / empty summary); leave_db +1
  (`the_attendance_calendar_sees_holidays_and_approved_leave_only`); permission_matrix 4/4 with 14 new `/v1/time` cases.
- tests/isolation: 38 passed (4 new tenant tables + 8 new FK probes + `FkTarget::Shift`).
- contracts/tools `check` → "lint clean, server matches contracts/openapi.yaml, client up to date".
- NOT run: `npm run typecheck` (root `npm ci`, CI runs it), demo-up end to end and the restore drill (seed SQL
  written; devops sign-off). Contract block generated from the server dump and inserted as text (no existing line changed).

### Merge of main (2026-12-12: #281 carry-over, #282 Today board) — own Postgres 17.6 on 127.0.0.1:55520
- Conflicts resolved keeping both sides; migration renamed `0018_time_attendance.sql` → `0019_time_attendance.sql`.
- `cargo test --workspace --no-fail-fast` (backend) → 85 test binaries green, 0 failed.
- tests/isolation → 38 passed (time + today tables, `FkTarget::Shift` + `TodayAlert`).
- contracts/tools `check` → "lint clean, server matches contracts/openapi.yaml, client up to date" (client regenerated).

## Deviations from the brief
- Update of a shift is `PUT /v1/time/shifts/{id}` (whole shift); assignments are deleted, not edited.
- Non-blocking follow-ups logged in T-0116 (b120-1 … b120-5).

## Log
- 2026-12-11 claude-backend: card created and claimed on orch/Owner instruction; worktree `.claude/worktrees/backend-t0120`
  (moved from `C:/dev/Datropix_HR-wt`, shell tools are restricted there).
- 2026-12-11 claude-backend: built migration 0018 + attendance crate + leave calendar port + people helpers + API + worker
  job + demo seed + registries; one full test run → see Evidence. → REVIEW.
- 2026-12-12 claude-backend: merged main (#281, #282), migration → 0019, tests re-run green; stays in REVIEW (approved, orch merges).
