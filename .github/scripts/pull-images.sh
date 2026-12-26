#!/usr/bin/env bash
# Pull images by digest, with retries (T-0275). Registries answer "toomanyrequests" for minutes at a time on the
# shared runner addresses; a pull that waits and tries again saves a whole re-run.
#
#   bash .github/scripts/pull-images.sh <image>@sha256:<digest> ...
#
# Every argument must be pinned by digest (refused otherwise). With GHCR_TOKEN set (a workflow's GITHUB_TOKEN with
# packages: read) the script logs in to ghcr.io in a throwaway DOCKER_CONFIG that is removed on exit, so the token
# never lands in ~/.docker/config.json and later steps cannot read it. The pulled images stay in the local store:
# a later `docker run` / `docker compose up` of the same reference uses them without pulling.
# PULL_ATTEMPTS (default 5) and PULL_WAIT (first wait in seconds, doubled each time, default 15) for tests.
set -euo pipefail

[ "$#" -gt 0 ] || { echo "usage: pull-images.sh <image>@sha256:<digest> ..." >&2; exit 2; }
for img in "$@"; do
  [[ $img =~ ^[a-z0-9.-]+(:[0-9]+)?/[a-z0-9._/-]+(:[A-Za-z0-9._-]+)?@sha256:[0-9a-f]{64}$ ]] \
    || { echo "::error::not pinned by digest: $img" >&2; exit 2; }
done

attempts=${PULL_ATTEMPTS:-5}
wait_s=${PULL_WAIT:-15}

if [ -n "${GHCR_TOKEN:-}" ]; then
  cfg=$(mktemp -d)
  trap 'rm -rf "$cfg"' EXIT
  export DOCKER_CONFIG="$cfg"
  printf '%s' "$GHCR_TOKEN" | docker login ghcr.io -u "${GITHUB_ACTOR:-ci}" --password-stdin >/dev/null
fi

for img in "$@"; do
  w=$wait_s
  for ((i = 1; ; i++)); do
    if docker pull -q "$img" >/dev/null; then
      echo "pulled $img"
      break
    fi
    if [ "$i" -ge "$attempts" ]; then
      echo "::error::pull failed $attempts times: $img" >&2
      exit 1
    fi
    echo "::warning::pull of $img failed (attempt $i/$attempts); next try in ${w}s"
    sleep "$w"
    w=$((w * 2))
  done
done
