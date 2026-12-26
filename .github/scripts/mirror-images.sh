#!/usr/bin/env bash
# Copy (or only check) the images listed in .github/image-mirror.txt to ghcr.io/mohaxnan/ci-mirror (T-0275).
# Called by .github/workflows/mirror-images.yml; rules: .github/CI.md "Images".
#
#   MODE=write  bash .github/scripts/mirror-images.sh   # push to main, manual run, weekly (job with packages: write)
#   MODE=verify bash .github/scripts/mirror-images.sh   # pull requests (job with packages: read): never pushes
#
# write : a copy that already answers with the pinned digest is skipped; a missing or different one is copied and
#         must then answer with the pinned digest (sha256 of the raw manifest), else the run fails.
# verify: a copy that answers with the pinned digest passes; a missing one passes only if its source serves the
#         pinned digest (notice: the copy is made after the merge to main, or by a manual run of the workflow);
#         a source that does not serve the pinned digest fails. Nothing is written in this mode.
#
# GHCR_TOKEN (the job token) is used in a throwaway DOCKER_CONFIG removed on exit. DEST overrides the namespace.
set -euo pipefail

mode=${MODE:-}
case "$mode" in write|verify) ;; *) echo "::error::MODE must be write or verify (got '${mode}')" >&2; exit 2 ;; esac
dest=${DEST:-ghcr.io/mohaxnan/ci-mirror}
list=${MIRROR_LIST:-.github/image-mirror.txt}

cfg=$(mktemp -d)
trap 'rm -rf "$cfg"' EXIT
export DOCKER_CONFIG="$cfg"
if [ -n "${GHCR_TOKEN:-}" ]; then
  printf '%s' "$GHCR_TOKEN" | docker login ghcr.io -u "${GITHUB_ACTOR:-ci}" --password-stdin >/dev/null
fi
summary=${GITHUB_STEP_SUMMARY:-/dev/null}

# digest_of <ref>: sha256 of the raw manifest (index or single) the registry serves for <ref>.
# A missing image prints nothing → the hash of nothing, which never equals a pinned digest.
digest_of() { { docker buildx imagetools inspect --raw "$1" 2>/dev/null || true; } | sha256sum | cut -d' ' -f1; }

# rounds <action> <want> <ref>...: up to 4 rounds over every ref (waits 30/60/120 s between rounds). Registries
# answer 429 for a while on the shared runner addresses; an index copy reads every platform's manifest.
#   action copy:<dst> → copy the ref to <dst>; action check → the ref serves the digest <want>.
rounds() {
  local action=$1 want=$2 w=30 r c; shift 2
  for r in 1 2 3 4; do
    for c in "$@"; do
      echo "round $r: $c"
      case "$action" in
        copy:*) docker buildx imagetools create --tag "${action#copy:}" "$c" </dev/null && return 0 ;;
        check)  [ "$(digest_of "$c")" = "$want" ] && return 0 ;;
      esac
    done
    [ "$r" -lt 4 ] && { echo "::warning::round $r failed ($action); next in ${w}s"; sleep "$w"; w=$((w * 2)); }
  done
  return 1
}

fail=0; n=0
while read -r src; do
  case "$src" in ''|'#'*) continue ;; esac
  [[ $src =~ ^([a-z0-9.-]+/([a-z0-9._-]+/)*)([a-z0-9._-]+):([A-Za-z0-9._-]+)@sha256:([0-9a-f]{64})$ ]] \
    || { echo "::error::bad line in $list: $src"; fail=1; continue; }
  name=${BASH_REMATCH[3]}; tag=${BASH_REMATCH[4]}; want=${BASH_REMATCH[5]}
  dst="$dest/$name:$tag"; n=$((n + 1))
  if [ "$(digest_of "$dst")" = "$want" ]; then echo "up to date: $dst@sha256:$want"; continue; fi
  # Docker official images: the same digests are also served by Google's Docker Hub mirror and Docker Hub itself
  # (fallbacks; only the pinned bytes are accepted, whichever source served them).
  srcs=("$src")
  case "$src" in public.ecr.aws/docker/library/*)
    srcs+=("mirror.gcr.io/library/$name:$tag@sha256:$want" "docker.io/library/$name:$tag@sha256:$want") ;;
  esac
  if [ "$mode" = verify ]; then
    if rounds check "$want" "${srcs[@]}"; then
      echo "::notice title=copy missing::$dst@sha256:$want is made after the merge to main (or by a manual run of mirror-images)" \
        | tee -a "$summary"
    else
      echo "::error title=source digest::no source serves $src"; fail=1
    fi
    continue
  fi
  echo "--- copy $src -> $dst"
  if ! rounds "copy:$dst" "$want" "${srcs[@]}"; then
    echo "::error::copy failed: $src"; fail=1; continue
  fi
  got=$(digest_of "$dst")
  if [ "$got" = "$want" ]; then
    echo "copied: $dst@sha256:$want" | tee -a "$summary"
  else
    echo "::error title=digest changed::$dst answers sha256:$got, expected sha256:$want"; fail=1
  fi
done < "$list"
[ "$n" -gt 0 ] || { echo "::error::no image listed"; exit 1; }
exit "$fail"
