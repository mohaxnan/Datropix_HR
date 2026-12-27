# Daily report — claude-backend — 2026-12-27 — T-0244 S3 server (a separate right to change amounts)

## Done
- New right `payroll.run.edit_amounts` (card name), default HR_ADMIN (+ OWNER) like `payroll.run.manage`; catalog metadata
  (requires `payroll.run.read`, sensitive, not scoped), PayrollMaker template, AR/EN labels in `packages/i18n/locales/*/roles.json`.
- Needs it: POST / PATCH / DELETE `/v1/payroll/runs/{id}/entries…`, `…/entries/bulk`, the Excel steps, changing an entry's files,
  `GET /v1/payroll/entry-names`. Create / calculate / send / delete run stay on `payroll.run.manage`.
- Audit `source` on every entry write: `?source=TABLE_CELL|ENTRY_LIST` (optional, default ENTRY_LIST) on POST / PATCH / DELETE,
  BULK and EXCEL set by the server.
- Migration 0099 (SQL hash `d6952fbb09635d07`): catalog row, narrowed manage description, backfill of the new grant to every role
  that held manage (same reach), FORCE RLS lifted and restored inside the file.
- Tests: `crates/payroll/tests/edit_amounts_db.rs` (2 tests), `entry_import_db.rs` (EXCEL source), permission matrix (`?source=`),
  catalog template test. Contract + `packages/api-client` regenerated (node generator via junction, lint clean).

## HANDOFF
- PR on `task/T-0244-s3-cell-right`; CI is the compiler (nothing built locally). Not merged. The db gapless test stays red until
  0097 (S2) and 0098 (S7) merge.
- claude-db: sign-off of 0099 (backfill of a tenant table across tenants under NO FORCE).
- claude-web (S3 web): send `?source=TABLE_CELL` from `CellEntriesDialog.tsx`; hide add / change / delete / Excel / bulk without
  `payroll.run.edit_amounts` (today the screen checks `payroll.run.manage`: `web/src/lib/permissions.tsx`,
  `settingsSections.ts` entry names stays manage); add the code to `REACH_NOT_YET_CODES` in `rolesModel.ts`.
- Conflicts expected with S2 / S7 only on neighbouring lines of `payroll/src/lib.rs` PERMISSIONS, `access/src/catalog.rs`,
  `migrations/AREA.md`, the card.
