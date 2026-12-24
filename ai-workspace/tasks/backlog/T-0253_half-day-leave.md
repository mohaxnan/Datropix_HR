# T-0253 — Half-day leave

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave (reference parity, capture 2026-12-24) |
| Deliverable | An employee can take the first or second half of a working day as leave; balance, attendance and payroll agree |
| Role | claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Size | L (3 slices) |
| Depends on | T-0254 S2 (day count from the employee's own schedule), T-0248 S2, T-0237 (attendance policies); shares `backend/crates/leave/**` |
| Reviewer | claude-qa (each slice) · claude-db signs the migration |
| Branch | task/T-0253-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Leave is whole days only today. After this card the company may switch on half-day leave. The employee picks one day and
"first half" or "second half"; the half's times come from his shift on that day; the balance counts 0.5 day; attendance
shows the half and does not treat it as late or early leave. This card takes over T-0248 S6 row 10 (hours stay with the
excuse policy, T-0237).

## Slices (each slice = one PR)

### S1 — table and server
- Company switch "half-day leave" (off by default), and per leave type "may be taken as a half day".
- A request can be for one day with part = FIRST_HALF / SECOND_HALF. Day counts and balances move from whole days to
  half-day precision everywhere they are stored and summed (migration checked by claude-db; no rounding loss).
- The half's start and end come from the employee's shift that day (split at the shift midpoint, or at the break if the
  pattern has one). No shift that day = refused with a clear reason.
- Two halves of the same day by one employee = one full day; overlap rules treat halves correctly.

### S2 — attendance and payroll read
- The day shows "half-day leave (first / second)"; the expected work window is the other half only, so no late, early
  leave or absence is raised for the leave half.
- Unpaid half-day leave deducts half a day; paid half-day leave changes nothing in pay.

### S3 — screens
- Request dialog: "half day" choice with first / second and the resulting times shown; team calendar and lists show the half.
- Settings: the company switch and the per-type switch.

## Scope
- In: the three slices, for annual and company leave types that allow it.
- Out (do NOT do here): hourly leave (excuse policy, T-0237); half days on event-based statutory leave (maternity, death,
  marriage, Hajj, exam) unless the law check says otherwise.

## Files / areas locked
- `backend/migrations/` (one new migration; number reserved by claude-orch)
- `backend/crates/leave/**`, `backend/crates/attendance/**` (S2 read only), `backend/crates/payroll/**` (S2 read only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/leave/**`, `web/src/modules/time/**` (the day label), mocks and i18n files

## Acceptance criteria
- [ ] Switch off = no change anywhere; existing leave, attendance and payroll tests green without change.
- [ ] A first-half request on a 08:00–16:00 shift covers 08:00–12:00, takes 0.5 day from the balance, and a punch at 12:00 is not late.
- [ ] Two half-day requests on one day equal one day; a half day overlapping a full-day leave is refused.
- [ ] Unpaid half day deducts exactly half the daily wage (money test); balances with halves sum without rounding drift over a year.
- [ ] No shift on the day → refused; a type that does not allow halves → refused.
- [ ] Screens in ar / en, phone width; mocks answer like the server; contract first, client regenerated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-07). Nothing built or run.
