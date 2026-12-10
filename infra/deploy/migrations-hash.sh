#!/usr/bin/env bash
# Print the migration-set hash of a release (T-0069, scope widened by T-0073): one sha256 over
#   - every *.sql file DIRECTLY in the migrations directory (sqlx reads that folder non-recursively, so a .sql in a
#     sub-directory is not a migration and does not count — claude-db #107 note), and
#   - every *.sql file DIRECTLY in the bootstrap directory (roles.sql, app_database.sql, maintenance_check.sql: the
#     bootstrap-migrate binary embeds them at compile time and runs them before `migrate` — claude-qa #107 m2),
# as "<file sha256>  <migrations|bootstrap>/<name>" lines in byte order (LC_ALL=C). Same files, same bytes, same
# names → same hash; any added, removed, renamed or edited .sql file in either set, or a move between the two
# sets, → another hash. Non-.sql files (README.md, AREA.md) do not count.
#
# Usage: infra/deploy/migrations-hash.sh [migrations_dir] [bootstrap_dir]
#        (defaults backend/migrations and backend/crates/db/bootstrap, relative to the current dir)
# Exit 2 when a directory is missing or holds no .sql file (fail closed: an empty set never "matches").
#
# Used by build-images.sh (label org.datropix.migrations.sha256 on every image it builds) — deploy.sh compares
# that label of the release images with the label of the Terraform-pinned bootstrap image.
set -euo pipefail

mig_dir="${1:-backend/migrations}"
boot_dir="${2:-backend/crates/db/bootstrap}"

# part <dir> <name>: "<sha256>  <name>/<file>" for each *.sql directly in <dir>, byte order
part() {
  local dir="$1" name="$2" list
  [ -d "$dir" ] || { echo "migrations-hash: no directory $dir" >&2; exit 2; }
  list=$(cd "$dir" && find . -mindepth 1 -maxdepth 1 -type f -name '*.sql' -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum)
  [ -n "$list" ] || { echo "migrations-hash: no .sql file directly in $dir" >&2; exit 2; }
  sed "s|  \./|  $name/|" <<<"$list"
}

m=$(part "$mig_dir" migrations)
b=$(part "$boot_dir" bootstrap)
printf '%s\n%s\n' "$m" "$b" | sha256sum | cut -d' ' -f1
