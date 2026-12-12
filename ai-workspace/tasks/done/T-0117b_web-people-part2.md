# T-0117b — Web: People screens part 2 (document/contract forms, nationality picker, org unit + position editing, Jisr Excel import)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | PR #264 (T-0117 web part 1) — this branch is STACKED on `task/T-0117-web-people-screens` |
| Reviewer | claude-qa (one round, FAST LANE PROTOCOL §7) |
| Branch | `task/T-0117b-web-people-part2` |
| Worktree | `C:\dev\Datropix_HR\.claude\worktrees\web-t0117b` |
| File locks | `web/src/modules/people/**`, `web/src/mocks/**`, `web/src/app/App.tsx` (one route), `web/package.json` + `package-lock.json` (2 deps), `packages/i18n/locales/{ar,en}/people.json` |
| Created | 2026-12-11 (claude-web, on the Owner's direct written task via claude-orch) |

## Goal
Owner task 2026-12-11: edit forms for identity documents and contracts (T-0117 API), nationality picker
(ISO list, Arabic names), org units + positions create/edit, and an "Import from Jisr Excel" page:
upload the .xlsx employee export, preview mapped rows in the browser (SheetJS CE, Apache-2.0), POST
create per row — synthetic test file only. One PR.

## Acceptance criteria
- [x] Documents tab: add / edit / delete (POST/PUT/DELETE `/v1/people/employees/{id}/documents`), dates in the calendar written on the document (Hijri kept as written + Gregorian), ID-number rules for NATIONAL_ID/IQAMA, server `details` → fields
- [x] Contract tab: add / edit (POST/PUT contracts), riyals typed → integer halalas (no floats), FIXED needs end date, probation ≤ 180 days, weekly hours 1–72, live total
- [x] Nationality picker: all ISO 3166 countries, names in ar/en, common nationalities first; value = alpha-3; profile shows the name
- [x] Org chart: add department, add sub-department, edit (parent list excludes itself + its sub-units; server `CYCLE`/`DUPLICATE` mapped)
- [x] Positions: add / edit (SSCO 4–10 digits, Arabic digits accepted)
- [x] `/people/import` ("Import from Jisr" button on the employee list): legal entity + .xlsx → header row found, columns auto-matched and re-mappable, per-row check with the employee-form validator, masked ID numbers, duplicates in file flagged, sequential POST with progress / stop / per-row result
- [x] Every screen: loading / empty / error / denied; ar + en; logical CSS + tokens (lint green); actions hidden for readers (server still decides)
- [x] Tests with synthetic data only (workbook built in memory; no file committed)

## Decisions (my defaults — Owner asked for speed)
1. Add/edit are dialogs on the existing pages (profile tabs, org chart, positions), not separate routes — fewer screens, same context. One shared `FormDialog` shell.
2. Document delete added (contract has it; small; confirm dialog). Contract delete does not exist in the contract.
3. SheetJS CE 0.20.3 from the official `cdn.sheetjs.com` tarball (the npm-registry `xlsx` 0.18.5 is outdated with known advisories). Lazy-loaded: own 488 kB chunk, only on the import page (budget 500 kB). File must start with the ZIP signature before SheetJS parses it; max 5 MB / 1000 rows; first sheet only; dates read as serial numbers (no time-zone shift).
4. Nationality names from `i18n-iso-countries` 7.14.0 (MIT; only ar + en locales registered, 33 kB chunk) instead of a hand-typed list. Native `<select>` with optgroups (common / all).
5. Jisr export column titles are NOT verified (no sample in either repo) → our own list of common Arabic/English HR header words + a mapping step where the user can change every column. Unknown department/position/gender/birth date → left empty with a warning; bad required fields → row not sent.
6. Rows are checked with the SAME `validate()` / `toInput()` as the add-employee form (one rule set). A Hijri birth date in the file is kept as written. Full names are split first / father / grandfather / family; compound names ("عبد الله") stay together.
7. The file is never uploaded; only the created employees go to the API, one POST per row (sequential, stoppable). No bulk endpoint exists.

## Evidence — one run at the end, 2026-12-11
- `npm run typecheck -w web` → 0 errors
- `npm run test -w web` → 20 files, **419 passed** (new: `peopleForms.test.ts` 9, `jisrImport.test.ts` 7, `peopleEdit.test.tsx` 13)
- `packages/i18n` → 13 passed (ar/en key parity)
- `npm run lint -w web` → clean
- `npm run build -w web` → main chunk 489.2 kB, xlsx chunk 488.4 kB, both ≤ 500 kB; no physical left/right CSS
- Real browser (headless Edge, `vite --mode mock`, port 5318, stopped after): import page `dir=rtl`, synthetic .xlsx → preview "جاهز 1 / يحتاج تصحيحًا 1" → 1 created; org-unit dialog, contract dialog, nationality select (251 options, SAU) render; no page errors (favicon 404 only)

## Follow-ups (one line each → T-0116 backlog style)
- Verify the auto-match against a real (anonymised) Jisr export header row; add its titles to `HEADER_ALIASES`.
- Import: optional manager / position-by-code mapping; a bulk endpoint if imports grow past ~1000 rows.
- Org units / positions delete (contract has DELETE; 409 IN_USE handling) not built.
