# backend/migrations — database schema history

Owner: claude-db. Plain SQL files `NNNN_snake_name.sql`, applied in order by `cargo run -p db --bin migrate`
(as `app_migrator`, one transaction per file; embedded into the `db` crate at build time).

- Never edit a merged file: every change is a new file with the next number.
- No personal data and no secrets in any file.
- Prerequisite on a new server: `backend/crates/db/bootstrap/roles.sql`, run once by an admin.

Change map (invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

## Release and rollback policy (claude-db sign-off on T-0069, PR #107)
The deploy only rolls when the Terraform-pinned bootstrap image carries **the same migration set** as the release
(`infra/deploy/migrations-hash.sh`: one sha256 over path + bytes of every `.sql` file, label
`org.datropix.migrations.sha256`). Why that is a sound "same migrations":
- sqlx 0.9.1 reads only top-level `<VERSION>_<DESCRIPTION>.sql` files; version, description, the
  `-- no-transaction` flag and the checksum stored in `_sqlx_migrations` (sha384 of the bytes, no ignored chars —
  we have no `sqlx.toml`) all come from the file name and bytes. Same names + same bytes ⇒ same migrator.
- Order is the numeric version, which is in the name, so the hash covers it. `.gitattributes` forces LF, so a
  Windows checkout cannot change the bytes.
- The hash also counts `.sql` files in sub-folders, which sqlx ignores: that can only cause a false stop (fail
  closed), never a false match. We keep no sub-folders here.

Rules every migration author follows (the guard does not check these; review does):
1. **Forward only.** No `.down.sql`, no schema rollback. A wrong migration is fixed by a new migration.
2. **Expand / contract.** Migration N must work with the code of release N-1: during the roll (and after a failed
   migrate run) old tasks run on the new schema. Destructive steps (drop / rename / NOT NULL on a used column) go in
   a later release, after no running code uses the old shape.
3. **Never delete or edit a merged file, also not in a revert.** Reverting a feature keeps its migration files and
   adds an undo migration if needed. A missing file changes the hash (deploy stops) and sqlx refuses a database that
   has a version the binary does not know (`VersionMissing`).

What happens when:
- **The guard refuses a release** (new migration, pin not bumped): images are pushed, nothing runs, the database
  and the services stay on the previous release. Fix = reviewed Terraform bump of the pin, then re-run the deploy.
- **The migrate step fails**: files that already ran in that execution stay committed (one transaction per file);
  the failing file is rolled back; no service rolls. Old code keeps running on that schema (rule 2). Fix forward.
- **Rolling back the app** to a release with an older migration set: the guard stops it (and sqlx would refuse the
  newer database anyway). The supported path is **roll forward** (a revert commit that keeps the migration files has
  the same set, so it passes). An app-only rollback that skips migrate is not supported yet; it needs a per-version
  label (version + sqlx checksum list) so the guard can check "release set is a prefix of the applied set" —
  follow-up idea, needed before production, not for staging.
