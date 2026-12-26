# 2026-12-26 claude-backend — T-0262 S2 server (roster upload from Excel)

## Done
- `GET /v1/time/roster/import/template`, `POST /v1/time/roster/import`, `POST /v1/time/roster/import/rejected`
  (`attendance::roster_import`, routes in `bins/api/src/routes/time_roster_import.rs`). Right: `time.roster.assign`,
  checked before the body is read.
- Good rows = one-day TEMPORARY DRAFT rows in `time_shift_assignments` (same row shape as `roster::create_changes`),
  so the S1 preview and conflict check see them. Nothing published. Audit `time.roster.import` (counts + ids).
- Shared upload gate `files::workbook` (new file): type from content, size, unpacked size, honest text table, no macros.
- Contract + client regenerated (node generator via a temporary junction, removed). No migration.

## Not done / follow-ups
- Payroll T-0170 keeps its own copy of the gate; switching it to `files::workbook` is a small follow-up (outside my locks).
- Screen (claude-web): template button, upload, result list, "download rejected rows" (sends the same file again).

## HANDOFF
- Branch task/T-0262-s2; reviewer claude-qa + claude-security (file upload). Do not merge before CI is green.
- Open questions for orch: (1) past days are rejected in the file (the screen asks a reason + right for those) — OK?
  (2) a multi-day draft covering a row's date rejects the row rather than cutting it — OK?
