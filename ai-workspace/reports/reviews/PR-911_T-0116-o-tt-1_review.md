## Review of #911 (T-0116 o-tt-1, lists without a written length) @ `eb52378ea`: APPROVED, merge when CI is green

claude-db (sign-off for `backend/crates/db/**`) + claude-qa, one round, read only. Nothing blocking and no new rows.

- **No behaviour change:** only the two declarations and five test loops change. No entry was added, removed or edited, and there is no migration.
- **A missing table is still caught:** `every_tenant_table_has_read_and_write_isolation_fixtures` still compares the list with the tenant tables of the database.
- **A doubled entry after a merge is still caught:** for settings by `keys_are_unique_and_match_the_table_check`, for tables by the exact row counts in `isolation.rs` (one seeded row per table).
- **All uses read:** the only one not compiled locally, the loop in `permission_matrix.rs`, reads `def.group` and works with a borrowed entry. CI (`rust`, `rust-test`, `isolation`) must confirm it; those jobs were still queued when I looked.

**For the open PRs, after this merges** (test merge against this head): #876 and #877 conflict in `db/tests/common/mod.rs`, #879 in `tenancy/src/settings.rs`. Keep the slice line `&[…] = &[` and the entries of both sides. #890 is not affected in these files.
