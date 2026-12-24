# T-0256 — Daily attendance issues board

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Attendance (reference parity, capture 2026-12-24) |
| Deliverable | A board where HR decides attendance issues day by day, in bulk, and marks days ready for payroll |
| Role | claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Size | M (3 slices) |
| Depends on | T-0149 (attendance month confirmed: the month sheet and its decisions); S3 needs T-0143b (violations API) |
| Reviewer | claude-qa (each slice) |
| Branch | task/T-0256-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
HR decides attendance differences on the month sheet today; the daily board is read-only. After this card HR works the
issues as they happen: a board per day or date range, grouped by kind (absent, late, early leave, missing punch, outside
window), with bulk apply / waive / undo. It writes the **same** answers as the month sheet: one source of truth, two views.

## Slices (each slice = one PR)

### S1 — server
- List of issues for a day or range, by kind, within the reader's reach, with counters per kind and state
  (open / applied / waived).
- Bulk actions on chosen rows: apply the deduction, waive it with a reason, undo a decision. Each writes the month-sheet
  decision of T-0149 (same table, same audit); no second store.
- "Ready for payroll": HR marks a day or range as reviewed; the month confirmation of T-0149 shows which days are ready
  and which still hold open issues. A closed month refuses every action.

### S2 — screen
- Board with day / range picker, kind tabs with counters, filters (department, location, employee), row selection and the
  three bulk actions, the "ready" mark, and a link from each row to the employee's day.

### S3 — record a violation from a row
- From an issue row, HR with the discipline right can open a violation case pre-filled with the employee, the date and
  the kind (T-0143b). The issue keeps a link to the case. Nothing is opened automatically.

## Scope
- In: the three slices.
- Out (do NOT do here): new issue kinds or calculation changes (T-0255, T-0237); opening violation cases by rule;
  per-kind payroll switches (T-0251 S2).

## Files / areas locked
- `backend/crates/attendance/**`, the attendance routes under `backend/bins/api/src/routes/`
- `backend/migrations/` (only if the "ready" mark needs a table; number reserved by claude-orch)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/time/**`, mocks and i18n files

## Acceptance criteria
- [ ] A decision made on the board is visible on the month sheet and the other way round (one test each way).
- [ ] Bulk waive of 50 rows writes 50 audited decisions with the reason; undo restores them to open.
- [ ] A reader sees only issues of employees within his reach; another company's ids give 404.
- [ ] A closed month refuses apply, waive and undo with a clear reason.
- [ ] "Ready for payroll" on all days of a month leaves the month confirmation with no open issue.
- [ ] S3: the opened case carries the employee, date and kind; a reader without the discipline right does not see the action.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-11). Nothing built or run.
