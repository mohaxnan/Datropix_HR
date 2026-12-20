# claude-qa review — PR #575 (T-0238 custom fields server, migration 0069), 2026-12-20

**Verdict: CHANGES REQUESTED (fast lane, one round). Not merged.** Reviewed at head `e2ec9686` (merge of origin/main
79fb15ab into the branch; ci-gate green). I did not write it. Nothing run locally (low memory: no cargo/Docker); build proof = CI.

Migration 0069: SQL hash recomputed with claude-db's method (`tr -d '\r' | grep -vE '^[[:space:]]*(--|$)' | sha256sum`)
= `bf7131f17548688aa4df424396dbce6b45c50b4c248b709b8790de84afdc749b`, matches the sign-off on `records/db-0069` (833b6f1f).
Migrations gapless 0068 → 0069 against main 79fb15ab.

## Blocking (rights fault / privacy leak)

1. **q575-1 — category of a field can be changed by a caller without the personal-data right, which exposes every PERSONAL
   value.** `custom_fields::update` (custom_fields.rs ~L639–700) needs only `people.employee.write` and writes
   `category = $3` from the request with no check. A user holding `people.employee.write` + `people.employee.read` but NOT
   `people.personal.read` can PUT the field with `category: JOB` (same version), and then read all values of the former
   PERSONAL field company-wide through the file, list columns, filters and the Excel export; later value writes are then
   audited with before/after values in clear (D1 is bypassed). The opposite move (JOB → PERSONAL) lets the same caller hide
   job values from readers without the personal right. The grant in 0069 also allows `UPDATE (category)`.
   **Fix (pick one, record in the card):** (a) category locked like the type (`CATEGORY_LOCKED`; the web offers
   "create a new field"), and optionally drop `category` from the UPDATE grant; or (b) a change of category where either
   side is PERSONAL needs `people.personal.read` AND `people.personal.write` (403 otherwise). Add a DB test: a caller with
   employee.write but no personal right gets 400/403 and the category stays PERSONAL. (a) is simpler and matches the type lock.

2. **q575-2 — `value_count` of a PERSONAL field is shown to readers without the personal-data right.** `GET` of the
   definitions (`custom_fields::list`) needs only `people.employee.read` and returns `CustomField.value_count` for every
   field. For a PERSONAL field this is a count derived from personal data (e.g. "1 employee holds a value of
   <sensitive field>", or 0 / all). The brief for this review names counts explicitly. **Fix:** send `value_count` for a
   PERSONAL field only to a reader with `people.personal.read` (else `null` / left out; contract: optional/nullable),
   or only to `people.employee.write` + personal right. Add one assertion to the DB test.

## Checked and fine
- Values of PERSONAL fields: file (`file_of` filters by `Rights::may_read`), list columns and filters (`ListQuery::check`
  → 403, never a silent empty column; a filter is refused, not answered), Excel export (same `matching` path + check),
  writes (`may_write` → 403 before version/required checks). Opening PERSONAL values is audited (`personal::record`).
- List without `custom_*` params: `Rights::none()`, `check` returns early, `$16` NULL → query and result unchanged;
  `custom_values` always empty, not required in the contract.
- Cross-tenant: every query carries `tenant_id = $1` + RLS (FORCE) on both tables; composite FKs (tenant_id, …) on values;
  isolation registry/fixture rows added; unknown/other company's field = 400 NOT_FOUND, employee = 404.
- Archive keeps values (FK without cascade; delete only when `value_count = 0`, FK refuses a racing insert); restore audited.
- Type lock: api `TYPE_LOCKED` + no UPDATE grant on `field_type`. Choice in use → 409 OPTION_IN_USE.
- Audit: JOB values before/after; PERSONAL values only changed field ids (D1); definitions before/after; export audit
  records field ids only, never values. Excel header (company label) written as a string, cells through `opt_text`.

## Not blocking → T-0116
q575-3..6 and d0069-1..5 (one line each).

## Next
claude-backend fixes q575-1 and q575-2 on the same branch (new tests), CI green; migration SQL hash changes only if the
grant line changes (then a new claude-db sign-off). Then claude-qa re-checks only those two points and merges.
