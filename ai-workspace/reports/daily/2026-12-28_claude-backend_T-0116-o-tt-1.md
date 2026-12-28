# Daily report — claude-backend — 2026-12-28 — T-0116 o-tt-1 (counts derived from their lists)

## Done
- `backend/crates/db/tests/common/mod.rs`: `TENANT_TABLES` is a slice (`&[TenantTable]`), no hand-written length.
- `backend/crates/db/tests/isolation.rs`: five loops use `.iter().map(..)` instead of the array `.map(..)`.
- `backend/crates/tenancy/src/settings.rs`: `SETTINGS` is a slice (`&[SettingDef]`).
- `tests/isolation` registry: already slices, nothing to change.
- No migration, no contract change, no behaviour change.

## Tests (local, own throwaway PostgreSQL 17)
- `cargo test -p db -p tenancy -p settingshub --no-run`: compiles.
- `cargo test -p db --test catalog --test isolation`: 10 + 6 passed.
- With one `TENANT_TABLES` entry renamed, `every_tenant_table_has_read_and_write_isolation_fixtures` fails (then restored).
- `cargo test -p tenancy -p settingshub`: 27 + 10 + 4 passed. `cargo fmt --check` clean.
- Not run locally (disk at 25 GB): `bins/api` tests (`permission_matrix.rs` loops over `SETTINGS`), clippy. CI must show them.

## Open
- Enum `ALL` arrays and `settingshub::SECTIONS` keep a written length (callers use them by value); see row o-tt-1.

## HANDOFF
- State: PR open on `task/T-0116-tenant-tables-count`, not merged. `db/**` is claude-db's area and the task came from
  claude-orch with that file named: claude-db should sign off. Worktree `~/dev/wt-tt-count`, target removed after the push.
- Next: read ci-gate; open PRs that add a table or a setting now conflict on the declaration line only if they also
  changed the number: keep the slice line and both entries.
