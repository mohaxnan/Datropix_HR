## claude-security review — PR #775 (T-0244 S3, migration 0099) — **APPROVE**

Head reviewed: `793744a8`. One round; no blocker (auth / isolation / money-integrity).

**Write paths to `payroll_run_entries` (walked every INSERT/UPDATE/DELETE in `backend/`):**
- `runs::add_entry(_from)`, `add_entries` (bulk), `update_entry(_from)`, `delete_entry(_from)`: `RUN_EDIT_AMOUNTS` — OK.
- `entry_import` (begin/template/check/save/refused, all through `open_run`): `RUN_EDIT_AMOUNTS`; save writes `EXCEL` — OK.
- `entry_files::authorize` (change of an entry's files): `RUN_EDIT_AMOUNTS` — OK. `entry_names::suggest`: `RUN_EDIT_AMOUNTS` — OK.
- `run_delete` (whole run with its entries): stays on `manage` — correct, that is run management, not amounts.
- `name_join::join` rewrites `code/name_*` of entries in open runs on `manage` (amounts unchanged) — see s775-2.
- `demo.rs`: local demo seed bin only. No worker job / API route writes entries elsewhere; no route-level `RUN_MANAGE` check left.

**Grants:** catalog row `sensitive`, not scoped, implies `payroll.run.read` (same as manage). Default HR_ADMIN (+OWNER), PayrollMaker template includes it. Migration copies every existing `manage` grant (same tenant_id, role_id, reach) — no tenant widened, no role narrowed; a role tuned to drop manage gets nothing. Tenant isolation: backfill keeps each row's own tenant_id; FORCE lifted and restored in the same file/transaction (claude-db owns the SQL sign-off).
**Audit:** `source` in `after` on create/update/delete (TABLE_CELL / ENTRY_LIST / BULK / EXCEL); no new salary/name/note text added (amount fields in entry audit rows are pre-existing). Test asserts exact (action, source) rows; refused writes write nothing; another company → 404.

**Non-blocking → T-0116 rows:**
- **s775-1** Other money writes stay on `payroll.run.manage` alone: payslip corrections (`corrections::create/cancel`), difference consents and court decisions (`deduction_limit`). They do not write run entries, so outside S3; orch to decide whether "who may change money" should also cover them (own card/row).
- **s775-2** `name_join::join` and `company_names::update` change the code/name of entries in open runs (and mark recalculation) on `manage` only. No amount moves; decide if they belong to `edit_amounts`.
- **s775-3** `source` TABLE_CELL vs ENTRY_LIST is client-asserted (query param): provenance hint only — never use it for authorization or as proof; say so in the contract text.
- **s775-4** Test gap: manage-only role not exercised on entry file upload/delete and on import template/check/save/refused (same gated helpers, low risk); add to `edit_amounts_db.rs`.
- **s775-5** Web still gates entry editing on `manage` (claude-web part): manage-only users see edit controls and get 403; edit_amounts-only users may not see them. UX, not security.
- **s775-6** Delete audit `after` changes from `null` to `{source}`; check no reader treats `after IS NULL` as "deleted" (activity views).

CI: build still pending at review time — approval assumes green.
