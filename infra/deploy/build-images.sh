#!/usr/bin/env bash
# Build the api + worker images for ECS Fargate (T-0053) and check them before anything is pushed.
#
# Usage: infra/deploy/build-images.sh <image-tag>        (run from the repo root)
#   Builds backend/Dockerfile targets `api` and `worker` (T-0052) for linux/amd64 (the task definitions
#   say X86_64) and tags them dxhr/<svc>:<image-tag> — the names infra/deploy/deploy.sh pushes.
#   Optional env: SERVICES (default "api worker").
#
# Checks (fail = exit 1): architecture amd64, OS linux, USER 65532:65532 (= the task-definition user in
# infra/modules/platform/ecs.tf), no secret-looking build arg / env in the image config.
# No credential is used or needed: this runs the same in a dry run and in a real deploy.
set -euo pipefail

tag="${1:?usage: build-images.sh <image-tag>}"
grep -Eq '^[A-Za-z0-9._-]{1,128}$' <<<"$tag" || { echo "invalid image tag: $tag" >&2; exit 2; }
services="${SERVICES:-api worker}"
want_user="65532:65532"
revision="$(git rev-parse HEAD 2>/dev/null || echo unknown)"

for svc in $services; do
  echo "::group::build dxhr/$svc:$tag"
  docker buildx build --platform linux/amd64 --load \
    -f backend/Dockerfile --target "$svc" \
    --label "org.opencontainers.image.revision=$revision" \
    --label "org.opencontainers.image.source=https://github.com/mohaxnan/Datropix_HR" \
    -t "dxhr/$svc:$tag" backend
  echo "::endgroup::"
done

fail=0
for svc in $services; do
  img="dxhr/$svc:$tag"
  arch=$(docker image inspect "$img" --format '{{.Architecture}}')
  os=$(docker image inspect "$img" --format '{{.Os}}')
  user=$(docker image inspect "$img" --format '{{.Config.User}}')
  envs=$(docker image inspect "$img" --format '{{range .Config.Env}}{{println .}}{{end}}')
  echo "$img: os=$os arch=$arch user=$user"
  [ "$arch" = "amd64" ] || { echo "::error::$img is $arch, ECS task definitions run X86_64 (amd64)"; fail=1; }
  [ "$os" = "linux" ] || { echo "::error::$img OS is $os"; fail=1; }
  [ "$user" = "$want_user" ] || { echo "::error::$img USER is '$user', task definitions run as $want_user"; fail=1; }
  if grep -Eiq '^[A-Z_]*(PASSWORD|SECRET|TOKEN|DATABASE_URL)[A-Z_]*=' <<<"$envs"; then
    echo "::error::$img bakes a credential-like variable into the image config"; fail=1
  fi
done
exit "$fail"
