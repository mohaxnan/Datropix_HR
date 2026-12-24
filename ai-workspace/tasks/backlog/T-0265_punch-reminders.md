# T-0265 — Punch reminders to the employee

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | Four reminders around the shift so an employee does not forget to punch |
| Role | claude-backend (then the mobile app) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Size | M (2 slices) |
| Depends on | T-0242 S2 (self punch), T-0173 (notifications), the mobile app (push); until push exists S1 delivers in-app and by email |
| Reviewer | claude-qa |
| Branch | task/T-0265-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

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

### S2 — settings screen and mobile push
- Settings screen under attendance settings; the mobile app registers for push and opens the punch screen from the reminder.

## Scope
- In: the two slices.
- Out (do NOT do here): reminders to managers; automatic punches; SMS.

## Files / areas locked
- `backend/crates/attendance/**` (reminder job), `backend/crates/alerts/**`, `backend/bins/worker/src/**` (wiring only)
- `backend/migrations/` (one new migration for the settings; number reserved by claude-orch)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/time/**`, `web/src/modules/notifications/**`, mocks and i18n files; the mobile app when it exists

## Acceptance criteria
- [ ] Each reminder fires once at the right minute for a scheduled self-punch employee, and not when the punch already exists.
- [ ] No reminder on leave, holiday, day off, or for an employee who does not punch himself.
- [ ] A location in another time zone gets its reminders at its local time.
- [ ] A job retry does not send a duplicate; a muted reminder is not sent.
- [ ] Settings audited; ar / en texts; contract first, client regenerated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-15). Nothing built or run.
