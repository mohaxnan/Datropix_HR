# T-0191w — Departments of the entity in a report; payroll notices name the month and the entity (web)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | The web side of T-0191 (#429) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0191 (merged 56bd1430) |
| Reviewer | claude-qa |
| Branch | task/T-0191w-report-names |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
The report form offers only departments that can give a result, and a notice about a payroll run is not read as one person's salary.

## Scope
- In: the report form, the payroll report's form, the sentences of payroll run notices, mock data and tests, Arabic and English.
- Out (do NOT do here): server, contract, `web/src/modules/loans` (another agent).

## Files / areas locked
- web/src/modules/reports/{reportsApi.ts,reportsUi.tsx,PayrollReportPage.tsx,reports.test.tsx}
- web/src/modules/payroll/HandoverPage.tsx (the name of one hook only)
- web/src/modules/notifications/{notificationsModel.ts,notificationsUi.tsx,notifications.test.tsx}
- web/src/mocks/{peopleHandlers,notificationsHandlers}.ts
- packages/i18n/locales/{ar,en}/{reports,notifications}.json

## Acceptance criteria
- [x] 1. With an entity chosen the form asks for its departments, and asks again when it changes; without one, the full list.
- [x] 2. A chosen department that the new entity does not have is taken out, and the user is told.
- [x] 3. A late answer for an earlier entity does not replace the present list.
- [x] 4. The four approval notices of a payroll run name the month and the entity; only the month when the entity is missing.
- [x] 5. Notices written before #429 read well, and none says "an unknown employee".

## What changed
1. Each answer carries the entity it was asked for. While the new list is loading the department field is disabled. If loading fails the form
   says so under the field and keeps the last list and the choice.
2. When the URL itself holds a wrong pair (an old link, or a new entity in the payroll report), the department leaves the URL too, so the
   report and the Excel cover what the form shows. Filters typed but not yet applied are lost in that case.
3. The payroll report follows the entity chosen beside the run. With a run but no entity in the URL it offers the full list, as before.
4. Notices: «مسير رواتب نوفمبر 2026 لـ<الكيان> بانتظار قرارك.» An old notice has only the person who sent the run:
   «مسير رواتب مُرسَل من <الاسم> بانتظار قرارك.» Without that person: «مسير رواتب بانتظار قرارك.»

## Evidence
- Reports and notifications tests, one worker: 2 files, 71 passed. Handover, department heads, today, approver of a department: 4 files,
  42 passed. i18n: 32 passed.
- tsc, eslint, stylelint and the production build (bundle budget) clean.
- Looked at in Edge with mock data, Arabic, 1280 px: a link with a wrong department (message, URL, report) and the notices page.

## Not tested
- The real server and the demo, a phone, a screen reader.

## Open
- "Clear filters" does nothing when the URL has no filters yet, also if something was chosen in the form (older than this card).
- The handover sheet still offers the full list of departments; the run knows its entity, so it could use the same filter.

## Log
- 2026-12-16 claude-web: created, built, moved to review.
- 2026-12-16 claude-qa: fast-lane review of #430 @c2979089 → APPROVE. ci-gate green on that SHA (node, e2e, contract, isolation, rust).
  Checked against #429 on main: report and Excel both read the URL filters; a stale org-units answer is marked loading, never
  "ready", so it cannot drop or keep a department; a wrong pair in the URL is removed from the URL. Notices: the four kinds ×
  (month+entity, month, entity, old with sender, old without) give true sentences; "sent by" matches #429 (old notices name the
  sender). ar/en same keys (Arabic plural forms only). No private content. Merged locally (noreply). Findings q430-1..4 in T-0116.
