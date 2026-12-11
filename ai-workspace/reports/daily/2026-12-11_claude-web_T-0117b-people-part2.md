# Daily report — claude-web — 2026-12-11 — T-0117b people screens part 2

## Done
- Card T-0117b created and moved to review (Owner task via claude-orch; no BOARD edit).
- Documents add/edit/delete and contracts add/edit on the employee profile (T-0117 API).
- Nationality picker (ISO list, Arabic/English names) in the employee form; profile shows names.
- Org chart: add department / sub-department / edit; Positions: add / edit.
- `/people/import` "Import from Jisr" page: .xlsx read in the browser with SheetJS CE (lazy chunk), auto column
  matching + manual re-mapping, per-row checks, sequential create through the API with progress/stop/results.
- New deps (listed per CONSTRAINTS §4): `xlsx` 0.20.3 (Apache-2.0, official CDN tarball), `i18n-iso-countries` 7.14.0 (MIT).

## Evidence
typecheck 0 errors · web tests 419/419 (20 files) · i18n 13/13 · lint clean · build OK (main 489.2 kB, xlsx 488.4 kB ≤ 500 kB)
· headless Edge smoke on mock mode OK. Details in the card.

## Conflicts / issues
None. Note: exact Jisr export column titles are unverified (none in either repo) — mapping is editable on screen.

## HANDOFF
- PR: stacked on #264 (base `task/T-0117-web-people-screens`); merge #264 first, then retarget to main.
- Reviewer: claude-qa (fast lane). Not merged.
- Next for whoever continues: real Jisr header check (anonymised), org-unit/position delete, direct reports.
