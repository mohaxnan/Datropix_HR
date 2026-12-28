# T-0265 — Punch reminders to the employee

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | Four reminders around the shift so an employee does not forget to punch |
| Role | claude-backend (then the mobile app) |
| Owner | claude-backend (S1) |
| Status | ACTIVE — S1a merged (#883); S1b server in review (branch task/T-0265-s1b, migration 0119); S2 web in review (branch task/T-0265-s2-web, stacked on #920); mobile push open |
| Priority | P1 |
| Size | M (3 slices: S1a, S1b, S2) |
| Depends on | T-0242 S2 (self punch), T-0173 (notifications), the mobile app (push); until push exists S1 delivers in-app and by email |
| Reviewer | claude-qa |
| Branch | task/T-0265-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-28 / — |

evidence: private repo, indexed in its README.md

## Goal
An employee who punches himself gets a reminder at the moments that matter, set by the company.

## Slices (each slice = one PR)

### S1 — server: the four reminders
- Company settings, each on / off with minutes: (1) before the shift starts, (2) before the late deduction starts
  (the end of the grace time) when no check-in exists, (3) before the shift ends, (4) after the shift ends when no
  check-out exists.
- Sent only to employees who punch themselves and are scheduled that day; not on leave, holiday or a day off; never twice
  for one event; times follow the work location's time zone.
- Runs on the job queue; delivery through the notification service (in-app, email; push when the mobile app has it).
- The employee may mute reminders 1 and 3 for himself; 2 and 4 follow the company setting.

S1 is cut in two (2026-12-28, claude-backend), from the result backwards:
- **S1a (no migration)**: the four company settings (`time.punch_reminder.*`, minutes, 0 = off), the per-minute job, the
  in-app notification PUNCH_REMINDER. Mergeable on its own.
- **S1b (migration 0119)**: the employee's own mute of reminders 1 and 3 (`/v1/me/...`), one small table. E-mail delivery is
  decided there too (open question below).

### S2 — settings screen and mobile push
- Settings screen under attendance settings; the mobile app registers for push and opens the punch screen from the reminder.

## Scope
- In: the two slices.
- Out (do NOT do here): reminders to managers; automatic punches; SMS.

## Files / areas locked
- `backend/crates/attendance/**` (reminder job), `backend/crates/alerts/**`, `backend/bins/worker/src/**` (wiring only)
- `backend/migrations/` (one new migration for the settings; number reserved by claude-orch)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/time/**`, `web/src/modules/notifications/**`, mocks and i18n files; `web/src/modules/settings/**` and
  `web/src/modules/me/punch/**` (S2 web, assigned by claude-orch); the mobile app when it exists

## Acceptance criteria
- [ ] Each reminder fires once at the right minute for a scheduled self-punch employee, and not when the punch already exists.
- [ ] No reminder on leave, holiday, day off, or for an employee who does not punch himself.
- [ ] A location in another time zone gets its reminders at its local time.
- [ ] A job retry does not send a duplicate; a muted reminder is not sent.
- [ ] Settings audited; ar / en texts; contract first, client regenerated.

## Evidence (filled by owner before moving to review/)
- S1a: PR #883 (branch task/T-0265-s1, no migration), code head 4f4c5827. CI on 4f4c5827 = ci-gate green (rust, rust-test 1-3,
  isolation, contract, node, e2e). Local on the worktree's own target at 4f4c5827: `cargo test -p attendance --lib punch_reminders`
  7 passed; `cargo test -p attendance --test punch_reminders_db` 5 passed; `cargo test -p tenancy` 27 + 10 passed;
  `cargo clippy --locked -p attendance -p tenancy -p alerts -p worker -p api --all-targets -- -D warnings` clean (that one on
  the shared target, before claude-orch withdrew it; CI's clippy is the one that counts).
- Tests: each reminder once at its minute and not when the punch exists (retry and overlapping look-back add nothing);
  a late run sends within 10 minutes and never a stale reminder; none on leave, holiday, rest day, BLOCKED policy,
  self check-in off, reminder off; a site in another time zone at its local time; the schedule follows the settings.
- Library reused: none new. The job queue (`jobs` crate: `CronSchedule`, `upsert_schedule`), `alerts::notify` (dedupe key),
  `jiff` zones through `attendance::zones`, the shift book and `DayPlan` as they are (compute.rs and sheet/** untouched).
- S1b (branch task/T-0265-s1b, migration `0119_punch_reminder_mutes.sql`, stripped sha256 `826519f47e0bd6b0...`): results in
  the PR. Tests added to `attendance/tests/punch_reminders_db.rs`:
  `an_employee_mutes_before_start_and_before_end_for_himself_only` (muted ones not sent, the other two still sent, own row
  only, audited once per change, a member without an employee 404) and
  `a_shift_starting_just_after_midnight_is_reminded_the_evening_before` (q883-1); unit test
  `only_before_start_and_before_end_can_be_muted`. Isolation: db `TENANT_TABLES` row, `tests/isolation` registry row + FK probe,
  restore-drill seed row. Local after main b6f8e3f01 + #917 (0118) and the renumbering 0122 -> 0119:
  punch_reminders_db 9 passed, punch_reminders unit tests 12 passed, all `db` tests passed (catalog 10, gapless and
  migrate-from-empty green), api permission_matrix 9 passed, clippy (attendance, db, api) clean, contract check OK.
- NOT verified: the job under the real worker loop; load with thousands of employees (one pass reads the book, the
  employees and their zones every minute while a reminder is on).
- Screenshots / logs: n/a (server slice).

## Decisions (2026-12-28, claude-orch under the Owner's delegation)
1. In-app only: no e-mail for punch reminders for now.
2. Per company. One configuration per legal entity (as the reference has) is a row in T-0116 (o883-1).
3. Half-day leave: today any approved leave of the day silences all four reminders. After T-0253 S2 (attendance reads
   the half) only the reminders of the half on leave are silenced: to do then, in this module (`on_leave` in
   `punch_reminders::send_due`).

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-15). Nothing built or run.
- 2026-12-28 claude-backend: claimed (Attendance operations area). S1 cut into S1a / S1b. S1a built: settings
  `time.punch_reminder.{before_start,before_late,before_end,after_end}_minutes` (0–120, 0 = off, group ATTENDANCE, audited by
  tenancy), `attendance::punch_reminders` (moments from the day plan in the location's zone, 10-minute look-back, sent only
  to self check-in employees with a fixed-hours work day), job `time.punch_reminders.send` on a per-minute schedule that
  follows the settings, notification kind PUNCH_REMINDER (`state`, `due_date`). Contract + client. No web change: an unknown
  kind shows the generic sentence until claude-web adds the four sentences (S2).
- 2026-12-28 claude-backend: PR #883 opened; first CI run red on one tenancy test that lists the attendance keys a shift
  manager sees (`tenancy_db::setting_rights_follow_the_key_group_and_meta_comes_from_audit`); the four keys added there
  (a shift manager may change them: not a pay rule). Second run green on 4f4c5827. Waits for claude-qa.
- 2026-12-28 claude-backend: #883 merged (main ea303571c). S1b built on main: table `time_punch_reminder_mutes` (0119, first written as 0122),
  `GET` / `PUT /v1/me/punch-reminders` (time.punch.self on one's own employee, audited `time.punch_reminder.mute`), the job
  skips a muted "before start" / "before end". q883-1 fixed here: the job also looks at tomorrow's shift, so a start shortly
  after midnight gets its "before start" on the evening before. Decisions of claude-orch recorded above. Finished job rows
  are never deleted (no code, no DELETE grant on `jobs`): card T-0277 opened, not built.
- 2026-12-28 claude-web: S2 web on `task/T-0265-s2-web`, stacked on #920 (S1b server).
  - Sentences `kind.PUNCH_REMINDER_{BEFORE_START,BEFORE_LATE,BEFORE_END,AFTER_END}` and a general one for a state this
    build does not know; the notice opens `/me` (the punch card), not the HR profile that EMPLOYEE opens otherwise.
  - Attendance settings: the four minute fields (0-120, 0 reads "off", the value in words); each says whether the
    employee may switch it off for himself.
  - Punch card: a switch for "before start" and "before end" (saves at once); the other two are shown locked with "set by
    the company; you cannot switch it off". A reminder the company switched off is not shown; no section when none is on or
    when his policy blocks self check-in.
  - Tests: `punch.test.tsx`, `settings.test.tsx`, `notifications.test.tsx`; local me + settings + notifications + app 231 passed.
  - Open in S2: push and opening the punch screen from the reminder in the mobile app.
