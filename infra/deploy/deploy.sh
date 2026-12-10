#!/usr/bin/env bash
# Roll a release to one environment (T-0053). Called by .github/workflows/deploy-staging.yml with the
# short-lived credentials of the GitHub OIDC deploy role — never with stored keys.
#
#   1. push the api/worker images AND the image-only dxhr/bootstrap-migrate:<tag> (T-0075; built for linux/amd64,
#      user 65532 — infra/deploy/build-images.sh) to <registry>/<prefix>/<svc>:<tag>. Changes nothing that runs
#      (immutable tags); done first so a stopped release can be pinned by the Terraform PR
#      (bootstrap_migrate_image = <registry>/<prefix>/bootstrap-migrate@sha256:<digest>). bootstrap-migrate is
#      NEVER rolled: no task definition is registered for it and no service is updated — only the Terraform
#      state machine runs it, with the image Terraform pinned.
#   1b. migration guard (T-0069), BEFORE the state machine starts or anything rolls: the state machine runs the
#      Terraform-pinned bootstrap image (T-0049 / PR #60 B1: the deploy role never chooses what runs with the
#      master or migrator secret), not the image of <tag>. So the release may only go on when that pinned image
#      carries exactly the release's migration set:
#        release  = label org.datropix.migrations.sha256 of every dxhr/<svc>:<tag>, bootstrap-migrate included
#                   (all equal; build-images.sh)
#        pinned   = state machine definition → pinned task-definition ARN (with revision) → its one container
#                   "bootstrap-migrate" → image (must be in ECR_REGISTRY) → docker pull → the same label
#      Equal → continue (step 2 then applies exactly the release's migrations before any roll).
#      Different / missing / unreadable → exit 1: nothing started, no task definition, nothing rolled. Fix = a
#      reviewed Terraform apply that sets bootstrap_migrate_image to an image built from this commit
#      (infra/deploy/README.md § New-release migrations), then re-run the deploy.
#   2. run DB bootstrap + migrations: start the Terraform-owned state machine (T-0049) with NO input and
#      wait for it; a failed migration stops the release before any service changes
#   3. register a new task-definition revision per service (latest revision, only the image and the
#      APP_VERSION variable change; the container user must be 65532:65532) and roll the service.
#      The APP_VERSION env var is INFORMATIONAL only (ECS console / logs): /health reports the version
#      compiled into the binary (build-images.sh --build-arg APP_VERSION, T-0064), which the env cannot change.
#   4. wait until the services are stable, then check GET <API_BASE_URL>/health answers version = <tag>
#      (the compare stays fully quoted: [ "$seen" = "$tag" ])
#   5. upload the web bundle and invalidate index.html
#
# Usage: infra/deploy/deploy.sh <staging|production> <image-tag>
#   Required env: AWS_REGION, ECR_REGISTRY (<acct>.dkr.ecr.<region>.amazonaws.com), WEB_BUCKET,
#                 CF_DISTRIBUTION_ID, BOOTSTRAP_STATE_MACHINE_ARN, API_BASE_URL (https://api.<domain>)
#   Optional env: SERVICES (default "api worker"; the services that are ROLLED — bootstrap-migrate is refused
#                 here, it is always pushed image-only), WEB_DIST (default web/dist), DRY_RUN=1,
#                 POLL_SECONDS (default 10), BOOTSTRAP_TIMEOUT_SECONDS (default 1900),
#                 HEALTH_TIMEOUT_SECONDS (default 300)
#   Production also requires CONFIRM_PRODUCTION=yes (set only by an approved production job).
#
# DRY_RUN=1 needs no AWS account and no credentials: it validates the inputs and prints every call it
# would make. infra/deploy/test-deploy.sh runs the real path against stub aws/docker/curl commands (CI `iac`).
#
# Logs: step names, ARNs and image tags only. Task definitions are written to a private temp dir and never
# printed (they name secret ARNs; values are never in them). The bootstrap execution is started without
# --input (the state machine ignores input anyway); this script never starts an ECS task itself.
set -euo pipefail

env_name="${1:?usage: deploy.sh <staging|production> <image-tag>}"
tag="${2:?usage: deploy.sh <staging|production> <image-tag>}"

case "$env_name" in
  staging) ;;
  production)
    if [ "${CONFIRM_PRODUCTION:-}" != "yes" ]; then
      echo "refusing: production deploy needs CONFIRM_PRODUCTION=yes (manual approved step)" >&2
      exit 2
    fi ;;
  *) echo "unknown environment: $env_name" >&2; exit 2 ;;
esac

# Whole-string match (grep would pass an embedded newline line by line). 1–64 = the api's APP_VERSION rule.
if ! [[ $tag =~ ^[A-Za-z0-9._-]{1,64}$ ]]; then
  echo "invalid image tag: $tag" >&2; exit 2
fi

: "${AWS_REGION:?}" "${ECR_REGISTRY:?}" "${WEB_BUCKET:?}" "${CF_DISTRIBUTION_ID:?}"
: "${BOOTSTRAP_STATE_MACHINE_ARN:?}" "${API_BASE_URL:?}"
case "$BOOTSTRAP_STATE_MACHINE_ARN" in
  arn:*:states:*:*:stateMachine:*-bootstrap-migrate) ;;
  *) echo "BOOTSTRAP_STATE_MACHINE_ARN is not a <name>-bootstrap-migrate state machine ARN" >&2; exit 2 ;;
esac
case "$API_BASE_URL" in
  https://*) ;;
  *) echo "API_BASE_URL must start with https://" >&2; exit 2 ;;
esac

services="${SERVICES:-api worker}"
# Pushed with every release, never rolled (T-0075; guardrail G14 pins this line).
image_only="bootstrap-migrate"
for svc in $services; do
  [[ $svc =~ ^[a-z][a-z0-9-]{0,31}$ ]] || { echo "invalid service name in SERVICES: $svc" >&2; exit 2; }
  if [ "$svc" = "$image_only" ]; then
    echo "refusing: $image_only is never rolled as a service (only the bootstrap state machine runs it); remove it from SERVICES" >&2
    exit 2
  fi
done
web_dist="${WEB_DIST:-web/dist}"
poll="${POLL_SECONDS:-10}"
step=$(( poll > 0 ? poll : 1 )) # loops count at least 1 per round, so POLL_SECONDS=0 (tests) still ends
bootstrap_timeout="${BOOTSTRAP_TIMEOUT_SECONDS:-1900}" # state machine task timeout is 1800 s
health_timeout="${HEALTH_TIMEOUT_SECONDS:-300}"
prefix="dxhr-${env_name}"
cluster="$prefix"
# The image's USER (backend/Dockerfile, distroless nonroot). Task definitions must run as the same user.
want_user="65532:65532"
dry="${DRY_RUN:-0}"

run() {
  if [ "$dry" = "1" ]; then printf 'DRY_RUN:'; printf ' %q' "$@"; printf '\n'; else "$@"; fi
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

echo "== deploy $tag to $env_name ($AWS_REGION) =="

if [ "$dry" != "1" ]; then
  aws ecr get-login-password --region "$AWS_REGION" \
    | docker login --username AWS --password-stdin "$ECR_REGISTRY" >/dev/null
fi

# ---------- 1. images ----------
# Pushing changes nothing that runs (immutable tags, no service, no task definition). It comes before the guard on
# purpose: when the guard stops, the release images are already in ECR for the Terraform PR to pin. The bootstrap
# image is pushed too (image-only: steps 3–4 never touch it).
for svc in $services $image_only; do
  repo="$ECR_REGISTRY/$prefix/$svc"
  run docker tag "dxhr/$svc:$tag" "$repo:$tag"
  run docker push --quiet "$repo:$tag"
done
echo "-- images pushed ($services + image-only $image_only)"
echo "-- pin candidate for a migration change: bootstrap_migrate_image = $ECR_REGISTRY/$prefix/$image_only@sha256:<digest of tag $tag> (infra/deploy/README.md § New-release migrations)"

# ---------- 1b. migration guard (T-0069): pinned bootstrap image must carry this release's migrations ----------
mig_label="org.datropix.migrations.sha256"
stop_mig() {
  echo "::error::migration guard: $1 — the state machine was NOT started and no service was changed (images of $tag are in ECR)." >&2
  echo "::error::A release whose backend/migrations or backend/crates/db/bootstrap SQL differ from the pinned bootstrap image needs a reviewed Terraform apply that sets bootstrap_migrate_image to an image of this commit first, then a re-run of this deploy (infra/deploy/README.md § New-release migrations)." >&2
  exit 1
}
label_of() { docker image inspect "$1" --format "{{ index .Config.Labels \"$mig_label\" }}" 2>/dev/null || true; }
if [ "$dry" = "1" ]; then
  echo "DRY_RUN: migration guard — label $mig_label of dxhr/{${services// /,},$image_only}:$tag must equal the label of the image pinned in $BOOTSTRAP_STATE_MACHINE_ARN (definition → task-definition revision → image, docker pull); stop on any difference"
else
  release_mig=""
  for svc in $services $image_only; do # the pushed bootstrap image must carry the same set (it is the pin candidate)
    m=$(label_of "dxhr/$svc:$tag")
    [[ $m =~ ^[0-9a-f]{64}$ ]] || stop_mig "dxhr/$svc:$tag has no valid $mig_label label (got '${m:-<none>}'; build it with build-images.sh)"
    [ -z "$release_mig" ] || [ "$m" = "$release_mig" ] || stop_mig "the release images disagree on their migration set"
    release_mig="$m"
  done
  def=$(aws stepfunctions describe-state-machine --state-machine-arn "$BOOTSTRAP_STATE_MACHINE_ARN" \
    --query definition --output text) || stop_mig "cannot read the bootstrap state machine definition"
  pin_td=$(jq -r '.States.RunBootstrapMigrate.Parameters.TaskDefinition // empty' <<<"$def" 2>/dev/null || true)
  [[ $pin_td =~ ^arn:aws(-[a-z]+)*:ecs:${AWS_REGION}:[0-9]{12}:task-definition/${prefix}-bootstrap-migrate:[0-9]+$ ]] \
    || stop_mig "the state machine does not run a pinned ${prefix}-bootstrap-migrate revision (got '${pin_td:-<none>}')"
  aws ecs describe-task-definition --task-definition "$pin_td" --query taskDefinition --output json \
    > "$work/bootstrap.json" || stop_mig "cannot read $pin_td"
  pin_img=$(jq -r --arg arn "$pin_td" 'select(.taskDefinitionArn == $arn)
      | [.containerDefinitions[] | select(.name == "bootstrap-migrate")]
      | if length == 1 then .[0].image else empty end' "$work/bootstrap.json" 2>/dev/null || true)
  case "$pin_img" in
    "$ECR_REGISTRY"/*) ;;
    *) stop_mig "the pinned bootstrap image is not in $ECR_REGISTRY (got '${pin_img:-<none>}')" ;;
  esac
  [[ ${pin_img#"$ECR_REGISTRY"/} =~ ^[a-z0-9._/-]+(:[A-Za-z0-9._-]+|@sha256:[0-9a-f]{64})$ ]] \
    || stop_mig "the pinned bootstrap image reference is malformed"
  docker pull --quiet --platform linux/amd64 "$pin_img" >/dev/null || stop_mig "cannot pull the pinned bootstrap image $pin_img"
  pin_mig=$(label_of "$pin_img")
  [[ $pin_mig =~ ^[0-9a-f]{64}$ ]] || stop_mig "the pinned bootstrap image $pin_img has no valid $mig_label label"
  [ "$pin_mig" = "$release_mig" ] \
    || stop_mig "release migration set ${release_mig:0:12} differs from the pinned bootstrap image's ${pin_mig:0:12} ($pin_img)"
  echo "-- migration guard: release and pinned bootstrap image carry the same migration set (${release_mig:0:12})"
fi

# ---------- 2. bootstrap + migrations (T-0049 state machine) ----------
# Execution names must be unique for 90 days: tag prefix + time.
exec_name="deploy-${tag:0:40}-$(date -u +%Y%m%dT%H%M%S)"
if [ "$dry" = "1" ]; then
  run aws stepfunctions start-execution --state-machine-arn "$BOOTSTRAP_STATE_MACHINE_ARN" --name "$exec_name"
  echo "DRY_RUN: wait until the execution is SUCCEEDED (fail on FAILED / TIMED_OUT / ABORTED)"
else
  exec_arn=$(aws stepfunctions start-execution --state-machine-arn "$BOOTSTRAP_STATE_MACHINE_ARN" \
    --name "$exec_name" --query executionArn --output text)
  echo "bootstrap-migrate started: $exec_arn"
  waited=0
  while :; do
    status=$(aws stepfunctions describe-execution --execution-arn "$exec_arn" --query status --output text)
    case "$status" in
      SUCCEEDED) echo "-- bootstrap-migrate SUCCEEDED"; break ;;
      RUNNING|PENDING_REDRIVE) ;;
      *) echo "::error::bootstrap-migrate ended $status — no service was changed. Logs: /$prefix/bootstrap-migrate" >&2
         exit 1 ;;
    esac
    if [ "$waited" -ge "$bootstrap_timeout" ]; then
      echo "::error::bootstrap-migrate still $status after ${bootstrap_timeout}s — no service was changed" >&2; exit 1
    fi
    sleep "$poll"; waited=$((waited + step))
  done
fi

# ---------- 3. new task-definition revisions + roll ----------
for svc in $services; do
  repo="$ECR_REGISTRY/$prefix/$svc"
  family="$prefix-$svc"
  if [ "$dry" = "1" ]; then
    echo "DRY_RUN: register $family with image $repo:$tag (APP_VERSION=$tag, user $want_user) and update service $svc"
    continue
  fi
  # Take the latest revision (it carries Terraform's current settings) and swap only the image + APP_VERSION
  # (informational env; the served version is compiled in).
  aws ecs describe-task-definition --task-definition "$family" --query taskDefinition --output json > "$work/$family.current.json"
  if ! jq -e --arg svc "$svc" --arg user "$want_user" \
      '[.containerDefinitions[] | select(.name == $svc)] | length == 1 and .[0].user == $user' \
      "$work/$family.current.json" >/dev/null; then
    echo "::error::$family: expected exactly one container '$svc' running as user $want_user (image USER). Fix Terraform (ecs.tf), not the deploy." >&2
    exit 1
  fi
  jq --arg svc "$svc" --arg img "$repo:$tag" --arg ver "$tag" '
      .containerDefinitions |= map(
        if .name == $svc then
          .image = $img
          | .environment = ([(.environment // [])[] | select(.name != "APP_VERSION")] + [{name: "APP_VERSION", value: $ver}])
        else . end)
      | del(.taskDefinitionArn, .revision, .status, .requiresAttributes, .compatibilities,
            .registeredAt, .registeredBy, .deregisteredAt)' \
    "$work/$family.current.json" > "$work/$family.json"
  new_arn=$(aws ecs register-task-definition --cli-input-json "file://$work/$family.json" \
    --query taskDefinition.taskDefinitionArn --output text)
  aws ecs update-service --cluster "$cluster" --service "$svc" --task-definition "$new_arn" >/dev/null
  echo "rolled $svc -> $new_arn"
done

if [ "$dry" != "1" ]; then
  for svc in $services; do
    aws ecs wait services-stable --cluster "$cluster" --services "$svc"
    echo "$svc stable"
  done
fi

# ---------- 4. the api really runs this release ----------
health_url="${API_BASE_URL%/}/health"
if [ "$dry" = "1" ]; then
  echo "DRY_RUN: GET $health_url until .version == $tag (max ${health_timeout}s)"
else
  waited=0; seen=""
  while :; do
    body=$(curl -fsS --max-time 10 "$health_url" 2>/dev/null || true)
    seen=$(jq -r '.version // empty' <<<"$body" 2>/dev/null || true)
    if [ "$seen" = "$tag" ]; then echo "-- /health reports version $seen"; break; fi
    if [ "$waited" -ge "$health_timeout" ]; then
      echo "::error::/health version is '${seen:-<no answer>}', expected '$tag' after ${health_timeout}s" >&2; exit 1
    fi
    sleep "$poll"; waited=$((waited + step))
  done
fi

# ---------- 5. web ----------
if [ -d "$web_dist" ]; then
  # Hashed assets: long cache. index.html: no cache, so a new release is picked up at once.
  run aws s3 sync "$web_dist" "s3://$WEB_BUCKET" --delete --exclude index.html \
    --cache-control "public,max-age=31536000,immutable" --only-show-errors
  run aws s3 cp "$web_dist/index.html" "s3://$WEB_BUCKET/index.html" --cache-control "no-cache" --only-show-errors
  run aws cloudfront create-invalidation --distribution-id "$CF_DISTRIBUTION_ID" --paths "/index.html" --query Invalidation.Id --output text
else
  echo "no $web_dist directory — web upload skipped"
fi

echo "== done: $env_name now runs $tag =="
