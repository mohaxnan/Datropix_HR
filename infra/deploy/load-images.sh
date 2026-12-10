#!/usr/bin/env bash
# Load the images the `build` job saved (deploy-staging.yml) and prove they are the ones it built (T-0053).
#
# Usage: infra/deploy/load-images.sh <release-dir> <image-tag> "<svc>=<image-id> <svc>=<image-id> ..."
#   <release-dir>/images/<svc>.tar.gz are `docker save | gzip` of dxhr/<svc>:<image-tag>.
#   The ids come from the build job's output (not from the artifact), so a changed artifact fails here.
# Checks (fail = exit 1): every listed service loads, its image id equals the recorded id, and it is still
# linux/amd64 with USER 65532:65532. Every image of REQUIRED_IMAGES (default "api worker bootstrap-migrate":
# the release deploy.sh pushes, T-0075) must be listed exactly once. Needs docker; no credential.
set -euo pipefail

rel="${1:?usage: load-images.sh <release-dir> <image-tag> <svc=id ...>}"
tag="${2:?usage: load-images.sh <release-dir> <image-tag> <svc=id ...>}"
ids="${3:?usage: load-images.sh <release-dir> <image-tag> <svc=id ...>}"
[[ $tag =~ ^[A-Za-z0-9._-]{1,64}$ ]] || { echo "invalid image tag: $tag" >&2; exit 2; }
required="${REQUIRED_IMAGES:-api worker bootstrap-migrate}"

fail=0; n=0; seen=" "
for pair in $ids; do
  svc="${pair%%=*}"; want="${pair#*=}"
  [[ $svc =~ ^[a-z][a-z0-9-]{0,31}$ && $want =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "::error::bad id entry: $pair" >&2; exit 2; }
  case "$seen" in *" $svc "*) echo "::error::$svc listed twice" >&2; exit 2 ;; esac
  seen="$seen$svc "
  f="$rel/images/$svc.tar.gz"
  [ -f "$f" ] || { echo "::error::missing $f" >&2; fail=1; continue; }
  gunzip -c "$f" | docker load >/dev/null
  img="dxhr/$svc:$tag"
  got=$(docker image inspect "$img" --format '{{.Id}}')
  arch=$(docker image inspect "$img" --format '{{.Architecture}}')
  user=$(docker image inspect "$img" --format '{{.Config.User}}')
  echo "$img: id=$got arch=$arch user=$user"
  [ "$got" = "$want" ] || { echo "::error::$img id $got differs from the build job's $want" >&2; fail=1; }
  [ "$arch" = "amd64" ] || { echo "::error::$img is $arch" >&2; fail=1; }
  [ "$user" = "65532:65532" ] || { echo "::error::$img USER is '$user'" >&2; fail=1; }
  n=$((n + 1))
done
[ "$n" -gt 0 ] || { echo "::error::no image listed" >&2; exit 2; }
for r in $required; do
  case "$seen" in *" $r "*) ;; *) echo "::error::release image $r is not in the build job's list (deploy.sh pushes it)" >&2; fail=1 ;; esac
done
exit "$fail"
