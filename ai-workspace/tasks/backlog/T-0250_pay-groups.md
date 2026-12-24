# T-0250 — Pay groups: several pay schedules per legal entity

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | A legal entity can run payroll for several groups of employees, each with its own cut-off, pay day and monthly run |
| Role | claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Size | L (3 slices) |
| Depends on | T-0244 S5 (period order), T-0240 (groups), T-0149 (attendance month), T-0150 (pay month); S3 after T-0236 (approval conditions) |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off (payroll change, PROTOCOL §7) |
| Branch | task/T-0250-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Today there is one pay run per legal entity and month (T-0244 names several schedules as out of scope). After this card a
legal entity can have several pay groups: each has its members, a cut-off day for the attendance window, a pay day, and
its own run per month. One default group keeps today's behaviour, so a company that never opens the setting sees no change.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — pay groups and one run per group and month
- Table "pay groups": legal entity, name ar / en, default flag (exactly one per legal entity), on / off.
- Members: every employee of the entity is in exactly one group; the default group holds everyone not placed elsewhere.
  Membership is dated; a move takes effect from the next open month, never inside a closed one.
- The pay run key becomes (legal entity, pay group, month). Existing runs are attached to the default group by the migration.
- Month order (T-0244 S5) is checked per group. Run list and run page show and filter by group.
- Rights: the existing payroll rights apply; reach can be limited to chosen groups.

### S2 — cut-off day and pay day per group
- Per group: "cut-off day" (the attendance window of a pay month runs from the day after last month's cut-off to this
  month's cut-off; default = calendar month) and "pay day" (shown on the run and used for the bank file date).
- The attendance month confirmed by T-0149 is read for the group's window. Days after the cut-off reach the next run.
- Changing the cut-off applies from the next unopened month and is refused while a run of the group is open.

### S3 — approval path by pay group
- The pay-run approval request carries the fact "pay group", so the company can route each group's run to its own chain
  (approval conditions, T-0236). No fixed approver.

## Scope
- In: the three slices; migration of existing runs to the default group; audit of group, member and setting changes.
- Out (do NOT do here): calculation settings per group (T-0251); payment batches (T-0261); weekly or bi-weekly pay periods;
  a different currency per group.

## Files / areas locked
- `backend/migrations/` (one new migration per slice; number reserved by claude-orch)
- `backend/crates/payroll/**`, the payroll routes under `backend/bins/api/src/routes/`
- `backend/crates/attendance/**` (S2: reading the month by window only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/payroll/**`, its mocks and i18n files

## Acceptance criteria
- [ ] S1: a company with no extra group runs payroll exactly as before (existing payroll tests green without change).
- [ ] S1: two groups in one entity each open, calculate and close their own run for the same month; an employee is never in two runs of a month.
- [ ] S1: an employee moved between groups mid-month is paid once, by the group that held him when the month opened.
- [ ] S2: with cut-off day 25, an absence on the 27th is in next month's run; the run page shows the window and the pay day.
- [ ] S2: a cut-off change is refused while a run of that group is open.
- [ ] S3: a chain with a condition on pay group is chosen for that group's run only.
- [ ] Money tests with real edge cases (joiner and leaver across the cut-off, February, group move); isolation test for the new tables; RLS on each.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server; every change audited.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-01). Nothing built or run.
