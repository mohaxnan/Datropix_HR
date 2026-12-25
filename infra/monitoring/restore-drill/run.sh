#!/bin/sh
# One command for the local restore drill (T-0048). From the repo root:
#   sh infra/monitoring/restore-drill/run.sh
# Needs Docker only. Starts ONE throw-away container (unique name, --network none, nothing published,
# repo folders mounted read-only), runs drill.sh inside it, removes it. Exit code 0 = PASS.
# Works from Linux/macOS sh and from Git Bash on Windows.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
# Git Bash: give Docker a Windows path and stop MSYS from rewriting the container paths.
if (cd "$root" && pwd -W) >/dev/null 2>&1; then
  root=$(cd "$root" && pwd -W)
  MSYS_NO_PATHCONV=1; export MSYS_NO_PATHCONV
fi

image=public.ecr.aws/docker/library/postgres:17.6-alpine@sha256:ef257d85f76e48da1c64832459b59fcaba1a4dac97bf5d7450c77753542eee94
# CI (T-0275) passes the GHCR copy of the SAME image: DRILL_IMAGE must end in the same <name>:<tag>@sha256:<digest>.
if [ -n "${DRILL_IMAGE:-}" ]; then
  [ "${DRILL_IMAGE##*/}" = "${image##*/}" ] || { echo "DRILL_IMAGE must be a copy of ${image##*/}, got $DRILL_IMAGE" >&2; exit 2; }
  image=$DRILL_IMAGE
fi

# DRILL_TAMPER_SQL / DRILL_TAMPER_AT are passed through only if set (negative controls, see drill.sh).
# T-0082 (claude-security #103 note): the drill only runs initdb/pg_ctl/psql as the postgres user in its own
# work dir, so the container gets no Linux capabilities, cannot gain privileges (setuid) and has a process cap
# (two clusters ≈ 20 processes + clients; 256 leaves room, stops a fork bomb).
exec docker run --rm --name "dxhr-restore-drill-$$" --user postgres --network none \
  --cap-drop ALL --security-opt no-new-privileges --pids-limit 256 \
  -e DRILL_TAMPER_SQL -e DRILL_TAMPER_AT \
  -v "$root/infra/monitoring/restore-drill:/drill:ro" \
  -v "$root/backend/migrations:/migrations:ro" \
  -v "$root/backend/crates/db/bootstrap:/bootstrap:ro" \
  "$image" sh /drill/drill.sh
