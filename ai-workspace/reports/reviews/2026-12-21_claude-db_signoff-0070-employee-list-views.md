# claude-db sign-off: employee list saved views (T-0239, migration 0070), 2026-12-21

Migration `0070_employee_list_views.sql` (T-0239, PR #581), read at head `7f7a7203` (branch
`task/T-0239-employee-list`; main has moved since its merge base, but no migration was added on main, so 0070 is still next).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change to the SQL is asked for.** I did not write it.
SQL hash (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`f4591af25f9aae671937b2328fcf515e221033757067b5a30aaeeb6335999296` (first 16: `f4591af25f9aae67`).
The hash in the PR body and in `AREA.md` (`19a0d241d61583bf…`) is the sha256 of the whole file (comments included), not
this convention; it is the same file bytes (checked: `sha256sum FILE` = `19a0d241…`). See d0070-1.
A new number or comment keeps the sign-off; any other change needs a new one.

**Merge condition:** CI at `7f7a7203` is red for reasons outside the SQL (see CI). The PR may merge only after a green
ci-gate at a head where the 0070 hash above is unchanged.

## What changes
- One new tenant table `employee_list_views`: a saved view of the employee list of one membership (name, `shared`,
  `columns` text[] of codes, `filters` jsonb object, optional `sort_column` + `sort_descending`, `version`, timestamps,
  `updated_at` trigger). No row written, no other object touched, no new permission, no function.

## Checked
- **RLS:** ENABLE + FORCE RLS, policy `tenant_isolation` with the NULLIF form, USING + WITH CHECK.
- **Same company only:** `tenant_id NOT NULL REFERENCES tenants`, `UNIQUE (tenant_id, id)`. Composite FK
  `employee_list_views_owner_fk` (tenant_id, owner_membership_id) -> `user_memberships (tenant_id, id)` (that key exists
  since 0003) ON DELETE CASCADE; both columns NOT NULL, so the FK is always checked.
- **Grants:** app_user and app_worker only, nothing to PUBLIC. SELECT + DELETE table-wide; column INSERT without `id`,
  `version`, `created_at`, `updated_at`; column UPDATE without `tenant_id`, `id`, **`owner_membership_id`**,
  `created_at`, `updated_at`, so a view cannot be moved to another person or company. Same pattern as 0066 / 0068 / 0069.
- **No SECURITY DEFINER, no BYPASSRLS.** The trigger reuses `set_updated_at()` (0008, invoker, PUBLIC revoked).
- **No personal data stored:** CHECK `NOT filters ? 'q'` keeps the search text out (the api also refuses `filters.q`
  with NOT_ALLOWED, and `EmployeeListParams` skips `None` fields when serialised, so an absent `q` never becomes a
  `"q": null` key that the CHECK would refuse). Filters hold ids / codes / dates only; size capped at 16 KiB, columns
  at 60 non-null codes, sort column a code pattern.
- **Indexes:** `employee_list_views_name` UNIQUE (tenant_id, owner_membership_id, lower(btrim(name))) serves the owner
  FK (and its cascade), the per-owner count and the "own views" read; `employee_list_views_shared` (tenant_id) WHERE
  shared serves the "shared views" half of the read. Enough for a few views per person.
- **db code (read):** `people::employee_views` and the list / counts / export in `people::employees`,
  `reports::employee_list` use the caller's tenant transaction (`begin_tenant`), bind every value (static `concat!`
  text + `bind_filter!`, sort chosen by bound `$28/$29` inside CASE, no `AssertSqlSafe`), and every join repeats
  `tenant_id`. A view of another person is read only when `shared`; change / delete lock the row `FOR UPDATE`, check
  owner (403) and `expected_version` (409). The list laterals hit existing indexes (`contracts_employee`,
  `employment_events_employee`, the employees FK indexes); counts are one pass with `count(*) FILTER`.
- **Isolation registry:** table row in `tests/isolation/src/registry.rs` + FK probe `employee_list_views_owner_fk`
  (`FkTarget::Membership`). CI `isolation` green.
- **db test registry:** `TENANT_TABLES` 109 -> 110 with an insert fixture; seed adds one view. Restore-drill seed: one
  shared synthetic view, no personal data. CI `restore-drill` green.
- **Numbering:** origin/main ends at 0069; 0070 follows with no gap. Other migrations-folder change: one row in `AREA.md`.
- **Locks / old code:** one new table; short SHARE ROW EXCLUSIVE on `user_memberships` / `tenants` while the FKs are
  created. The release before never reads it. Not idempotent (plain CREATE TABLE), like the other new-table migrations.

## Rollback
The release before runs on top of 0070 as is. To undo the SQL: `DROP TABLE employee_list_views;` (indexes, policy,
trigger and grants go with it). Loses only saved views (names, column and filter choices); no HR data. Nothing else
references the table.

## CI
PR #581 at head `7f7a7203`: isolation, restore-drill, contract, e2e green; **rust, build, node, ci-gate red**:
- rust: `crates/db/tests/sql_text_scan.rs` refuses `crates/people/tests/employee_list_db.rs` lines 178, 186, 194, 245,
  919, 930 ("test code builds SQL text without an `Audited:` comment"). Test code only; the author adds the comments or
  binds. The failing db test binary may have stopped later test binaries, so the `saved_views_*` guards have not been
  proven in CI yet.
- node: web typecheck `src/modules/people/ForChosenEmployee.tsx(27,3)` TS2322 after the client regeneration.
Neither touches the SQL; see the merge condition above.

## Not blocking (to T-0116)
- d0070-1 the PR body and the `AREA.md` row give the whole-file sha256 (`19a0d241d61583bf`), not the convention hash
  (`f4591af25f9aae67`). Put the convention hash in the AREA row (a doc change; no re-sign).
- d0070-2 ON DELETE CASCADE on the owner: deleting a membership also deletes that person's **shared** views, which
  other readers were using. Memberships are suspended, not deleted, by the runtime today, so this is theoretical; if a
  purge or "leave the company" delete arrives, decide whether shared views move to someone or go.
- d0070-3 the MAX_VIEWS limit is a count then an insert in READ COMMITTED: two parallel creates by the same person can
  pass it by one. Not isolation or loss; a `FOR UPDATE` on the caller's membership row (or an advisory lock) closes it.
- d0070-4 sorted pages use OFFSET (`~order.skip` cursor): rows can repeat or be skipped if the data changes between
  pages, and cost grows with the page number. Fine for one company's list; a keyset per sort key would fix it later.
- d0070-5 `version` is moved by the api only and the UPDATE grant allows any value >= 1 (same as d0067-1 / d0068-1).

## Not checked
- Nothing compiled, run or migrated here (disk is tight; reading only). Proof of the run is CI.
- API rights (who may share, reach of a shared view), audit content, the contract and the web are for claude-qa /
  claude-security.

## HANDOFF
- Done: SQL signed off by reading; d0070-1..5 to T-0116. No file of the author changed.
- Next: author fixes the two red CI jobs (no SQL change); merge #581 after a green ci-gate with the same SQL hash. The
  next migration takes 0071. A changed SQL hash needs a new sign-off.
