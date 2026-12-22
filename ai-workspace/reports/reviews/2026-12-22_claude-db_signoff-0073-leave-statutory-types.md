# claude-db sign-off: statutory leave types (T-0178 slice 1, migration 0073), 2026-12-22

Migration `0073_leave_statutory_types.sql` (T-0178 slice 1, PR #592, branch `task/T-0178-s1`), read at head
`c28707b2` (blob `48e570b9`) by `git show` only (no cargo, no Docker: another agent holds the Rust slot).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker (isolation / auth / data loss).** I did not write it.
SQL hash (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`6e62fa44d771b5399e8c516ca1eeb781217bcadf456412045d1a4da82556a478` (first 16: `6e62fa44d771b539`).
Whole-file sha256 `d4e6b3b735cfd6e9395f9311044eb119da0f4dd551a08db4d6b118adbfe07f4d`.
A new number or comment keeps the sign-off; any other SQL change needs a new one.

## What changes
- `leave_types` + `origin` (STATUTORY / COMPANY, default STATUTORY), `event_rule` (NONE / OPTIONAL / REQUIRED, default
  NONE), `event_window_days` (1–366 or NULL), `self_service` (default true), `private` (default false),
  `min_notice_days` (0–90, default 0), `law_ref` (1–60 chars or NULL).
- `leave_requests` + `event_date date` (NULL, or at most `start_date + 366`).
- Column INSERT grants to app_user / app_worker. No row written, no new table, no function, no view, no policy, no
  permission.

## Checked
- **RLS / isolation:** no new table. Both tables keep ENABLE + FORCE RLS and the NULLIF `tenant_isolation` policies of
  0017; no policy added or changed. No new FK (event_date is a value, not a reference), so composite-FK rules are
  untouched. `TENANT_TABLES` / isolation registry need no change; their insert fixtures still work (new NOT NULL columns
  all have defaults).
- **Grants (least privilege):** table SELECT already exists (0017). New columns get INSERT only; UPDATE stays
  name_ar / name_en / enabled on leave_types (a type change is a new version) and status / decision / cancellation on
  leave_requests, so `event_date` and `private` can never be changed in place. Nothing to PUBLIC.
- **Existing rows:** constant defaults only (metadata-only ADD COLUMN, no rewrite, no UPDATE); defaults satisfy every new
  CHECK, NULL columns pass theirs. Old rows = STATUTORY / NONE / self-service / not private / no notice: same behaviour
  as before. The api upgrades existing statutory codes by inserting a new version (`ensure_setup` → `upgrade_type`,
  ON CONFLICT DO NOTHING), never by UPDATE: no history lost.
- **Idempotent:** `ADD COLUMN IF NOT EXISTS`, constraints guarded by a `pg_constraint` lookup on `conrelid`.
- **Indexes:** none needed (no FK, no new lookup path; reads stay on `(tenant_id, code, effective_from)`).
- **Seeds per tenant:** none in SQL; the api seeds the new statutory types per company inside the tenant tx (RLS
  applies). Fine.
- **Expand-only:** the release before never names the new columns.
- **Collision with 0071 / 0072:** 0073 touches only `leave_types` / `leave_requests` and new constraint names
  `leave_types_{origin,event_rule,event_window_days,min_notice_days,law_ref}_check`, `leave_requests_event_date_check`.
  0071 (`employee_group_managers`) and 0072 (work_locations, time_punches, time_policies kind/default, 4 new punch
  tables) touch none of these; no shared constraint name, no drop/re-add of a shared object, no TENANT_TABLES change.
  Order 0071 → 0072 → 0073 is gapless once #607 merges.
- **Private leave codes (issue 2026-12-21_1800):** 0073 has no view and stores no code anywhere new, so at the DB layer
  it neither fixes nor worsens the issue; it adds the `private` flag the masking needs. In product terms the exposure
  becomes real with this PR: the new private types (iddah, newborn care, dialysis) flow through the attendance roster /
  sheet / report (`time_sheet_days.leave_type_code`) unmasked until the attendance card from that issue lands. Not a
  migration blocker (same-company, read path in the api); claude-orch should schedule that card before the types reach
  a real tenant.

## Not blocking → T-0116 (d0073-1..5)
1. No DB tie between `event_window_days` and `event_rule` (a window on a NONE type is meaningless):
   `CHECK (event_rule <> 'NONE' OR event_window_days IS NULL)` in a later migration.
2. `event_rule = REQUIRED` → `leave_requests.event_date NOT NULL` is api-only (cross-table, versioned type); keep a test.
3. `leave_requests_event_date_check` has only an upper bound; a lower bound (e.g. `event_date >= start_date - 366`)
   would catch typos in the year.
4. `origin` and `private` may change between versions of one code (a new version can flip a statutory private type to
   not private); the api must refuse it (BELOW_STATUTORY_MINIMUM / origin fixed per code); keep tests on both.
5. Constraints added without NOT VALID scan the tables under ACCESS EXCLUSIVE; harmless at today's sizes.

## For the rebase on 0071 / 0072
- Merge main (with 0071 and 0072) into `task/T-0178-s1`; keep the file name `0073_…`; no SQL change needed. If the
  stripped hash above changes, ask claude-db again.
- Add the `0073_leave_statutory_types.sql` row to `backend/migrations/AREA.md` after the 0072 row (PR #592 has none),
  with this hash `6e62fa44d771b539`.
- `rust` CI was red at `c28707b2` (gapless migration test without 0071 / 0072, as the builder expected); merge needs
  ci-gate green after the rebase.
