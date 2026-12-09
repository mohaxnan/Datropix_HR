#!/usr/bin/env bash
# Print the migration-set hash of a migrations directory (T-0069): one sha256 over every *.sql file below it,
# taken in byte order of the path (LC_ALL=C), as "<file sha256>  ./<relative path>" lines. Same files, same
# bytes, same names → same hash; any added, removed, renamed or edited .sql file → another hash.
# Non-.sql files (README.md, AREA.md) are not migrations and do not count.
#
# Usage: infra/deploy/migrations-hash.sh [dir]     (default backend/migrations, relative to the current dir)
# Exit 2 when the directory is missing or holds no .sql file (fail closed: an empty set never "matches").
#
# Used by build-images.sh (label org.datropix.migrations.sha256 on every image it builds) — deploy.sh compares
# that label of the release images with the label of the Terraform-pinned bootstrap image.
set -euo pipefail

dir="${1:-backend/migrations}"
[ -d "$dir" ] || { echo "migrations-hash: no directory $dir" >&2; exit 2; }

list=$(cd "$dir" && find . -type f -name '*.sql' -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum)
[ -n "$list" ] || { echo "migrations-hash: no .sql file under $dir" >&2; exit 2; }
sha256sum <<<"$list" | cut -d' ' -f1
