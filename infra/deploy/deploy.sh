#!/usr/bin/env bash
# Roll a release to one environment (T-0053). Called by .github/workflows/deploy-staging.yml with the
# short-lived credentials of the GitHub OIDC deploy role — never with stored keys.
#
#   1. push the api/worker images (built for linux/amd64, user 65532 — infra/deploy/build-images.sh)
#   2. run DB bootstrap + migrations: start the Terraform-owned state machine (T-0049) with NO input and
#      wait for it; a failed migration stops the release before any service changes
#      NOTE: the state machine runs the Terraform-pinned bootstrap image (T-0049), NOT the image of <tag>.
#      Migrations added in this release therefore do not run here yet — a blocker for STAGING_DEPLOY_ENABLED
#      (card T-0053 § Blockers for enabling, follow-up card requested from claude-orch).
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
#   Optional env: SERVICES (default "api worker"), WEB_DIST (default web/dist), DRY_RUN=1,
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

# ---------- 1. images ----------
if [ "$dry" != "1" ]; then
  aws ecr get-login-password --region "$AWS_REGION" \
    | docker login --username AWS --password-stdin "$ECR_REGISTRY" >/dev/null
fi
for svc in $services; do
  repo="$ECR_REGISTRY/$prefix/$svc"
  run docker tag "dxhr/$svc:$tag" "$repo:$tag"
  run docker push --quiet "$repo:$tag"
done
echo "-- images pushed"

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
