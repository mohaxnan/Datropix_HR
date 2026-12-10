#!/usr/bin/env bash
# Build the api + worker images for ECS Fargate (T-0053) and check them before anything is pushed.
#
# Usage: infra/deploy/build-images.sh <image-tag>        (run from the repo root)
#   Builds backend/Dockerfile targets `api` and `worker` (T-0052) for linux/amd64 (the task definitions
#   say X86_64) and tags them dxhr/<svc>:<image-tag> — the names infra/deploy/deploy.sh pushes.
#   The tag is also passed as --build-arg APP_VERSION=<image-tag>: the api bakes it in at COMPILE time
#   (T-0064, `option_env!`, builder-stage ARG only) and serves it on GET /health, which deploy.sh compares
#   with the tag after the roll. Without it the binary says "dev" and every live deploy fails its check.
#   Every image also gets the label org.datropix.migrations.sha256 = migrations-hash.sh of backend/migrations
#   + backend/crates/db/bootstrap (the .sql sets embedded at compile time; T-0073 added the bootstrap SQL). deploy.sh compares it with the same label on the
#   Terraform-pinned bootstrap image and refuses to roll on any difference (T-0069). An image for the
#   bootstrap task must be built by this script too, or it has no label and every deploy stops: target
#   `bootstrap-migrate` (T-0072) → dxhr/bootstrap-migrate:<tag>, same APP_VERSION and same label. After the
#   per-image checks, every built image must carry the SAME label value (one migration set per release).
#   Optional env: SERVICES (default "api worker bootstrap-migrate"), MIGRATIONS_DIR (default
#   backend/migrations) and BOOTSTRAP_SQL_DIR (default backend/crates/db/bootstrap) — tests only.
#
# Checks (fail = exit 1): architecture amd64, OS linux, USER 65532:65532 (= the task-definition user in
# infra/modules/platform/ecs.tf), no secret-looking build arg / env in the image config, migrations label
# present and equal to the hash computed here.
# No credential is used or needed: this runs the same in a dry run and in a real deploy — and in CI it runs
# in a job WITHOUT id-token permission (deploy-staging.yml `build`).
set -euo pipefail

tag="${1:?usage: build-images.sh <image-tag>}"
# Same rule as the api's APP_VERSION const check (T-0064): 1–64 of [0-9A-Za-z._-]. [[ =~ ]] tests the whole
# string (grep would pass a value with an embedded newline line by line).
[[ $tag =~ ^[A-Za-z0-9._-]{1,64}$ ]] || { echo "invalid image tag: $tag" >&2; exit 2; }
services="${SERVICES:-api worker bootstrap-migrate}"
want_user="65532:65532"
revision="$(git rev-parse HEAD 2>/dev/null || echo unknown)"
mig_label="org.datropix.migrations.sha256"
migrations="$(bash "$(dirname "$0")/migrations-hash.sh" "${MIGRATIONS_DIR:-backend/migrations}" \
  "${BOOTSTRAP_SQL_DIR:-backend/crates/db/bootstrap}")" || {
  echo "::error::cannot hash the migration set (migrations-hash.sh)" >&2; exit 1; }
echo "migration set: $migrations"

for svc in $services; do
  echo "::group::build dxhr/$svc:$tag"
  docker buildx build --platform linux/amd64 --load \
    -f backend/Dockerfile --target "$svc" \
    --build-arg "APP_VERSION=$tag" \
    --label "$mig_label=$migrations" \
    --label "org.opencontainers.image.revision=$revision" \
    --label "org.opencontainers.image.source=https://github.com/mohaxnan/Datropix_HR" \
    -t "dxhr/$svc:$tag" backend
  echo "::endgroup::"
done

fail=0
labels=""
for svc in $services; do
  img="dxhr/$svc:$tag"
  arch=$(docker image inspect "$img" --format '{{.Architecture}}')
  os=$(docker image inspect "$img" --format '{{.Os}}')
  user=$(docker image inspect "$img" --format '{{.Config.User}}')
  envs=$(docker image inspect "$img" --format '{{range .Config.Env}}{{println .}}{{end}}')
  mig=$(docker image inspect "$img" --format "{{ index .Config.Labels \"$mig_label\" }}")
  echo "$img: os=$os arch=$arch user=$user migrations=$mig"
  labels+="$mig"$'\n'
  [ "$mig" = "$migrations" ] || { echo "::error::$img label $mig_label is '$mig', expected $migrations"; fail=1; }
  [ "$arch" = "amd64" ] || { echo "::error::$img is $arch, ECS task definitions run X86_64 (amd64)"; fail=1; }
  [ "$os" = "linux" ] || { echo "::error::$img OS is $os"; fail=1; }
  [ "$user" = "$want_user" ] || { echo "::error::$img USER is '$user', task definitions run as $want_user"; fail=1; }
  if grep -Eiq '^[A-Z_]*(PASSWORD|SECRET|TOKEN|DATABASE_URL)[A-Z_]*=' <<<"$envs"; then
    echo "::error::$img bakes a credential-like variable into the image config"; fail=1
  fi
done
# One release = one migration set: api, worker and bootstrap-migrate must agree with each other (T-0072).
distinct=$(printf '%s' "$labels" | sort -u | grep -c . || true)
if [ "$distinct" -ne 1 ]; then
  echo "::error::the images carry $distinct different $mig_label values; all must be equal"; fail=1
else
  echo "all images ($services) carry $mig_label=$migrations"
fi
exit "$fail"
