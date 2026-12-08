#!/usr/bin/env bash
# Roll a release to one environment: push images, register new task-definition revisions, roll the
# ECS services, upload the web bundle and invalidate CloudFront. Called by the deploy workflow
# (see infra/deploy/README.md) with AWS credentials from GitHub OIDC — never with stored keys.
#
# Usage: infra/deploy/deploy.sh <staging|production> <image-tag>
#   Required env: AWS_REGION, ECR_REGISTRY (<acct>.dkr.ecr.<region>.amazonaws.com),
#                 WEB_BUCKET, CF_DISTRIBUTION_ID
#   Optional env: SERVICES (default "api worker"), WEB_DIST (default web/dist), DRY_RUN=1
#   Production also requires CONFIRM_PRODUCTION=yes (set only by the approved production job).
#
# Images must already be built and tagged locally as dxhr/<service>:<image-tag>.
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

if ! printf '%s' "$tag" | grep -Eq '^[A-Za-z0-9._-]{1,128}$'; then
  echo "invalid image tag: $tag" >&2; exit 2
fi

: "${AWS_REGION:?}" "${ECR_REGISTRY:?}" "${WEB_BUCKET:?}" "${CF_DISTRIBUTION_ID:?}"
services="${SERVICES:-api worker}"
web_dist="${WEB_DIST:-web/dist}"
prefix="dxhr-${env_name}"
cluster="$prefix"

run() {
  if [ "${DRY_RUN:-0}" = "1" ]; then printf 'DRY_RUN:'; printf ' %q' "$@"; printf '\n'; else "$@"; fi
}

echo "== deploy $tag to $env_name ($AWS_REGION) =="

if [ "${DRY_RUN:-0}" != "1" ]; then
  aws ecr get-login-password --region "$AWS_REGION" \
    | docker login --username AWS --password-stdin "$ECR_REGISTRY"
fi

for svc in $services; do
  repo="$ECR_REGISTRY/$prefix/$svc"
  run docker tag "dxhr/$svc:$tag" "$repo:$tag"
  run docker push "$repo:$tag"

  family="$prefix-$svc"
  if [ "${DRY_RUN:-0}" = "1" ]; then
    echo "DRY_RUN: register $family with image $repo:$tag and update service $svc"
    continue
  fi
  # Take the latest revision (it carries Terraform's current settings) and swap only the image.
  aws ecs describe-task-definition --task-definition "$family" --query taskDefinition --output json \
    | jq --arg img "$repo:$tag" '
        .containerDefinitions[0].image = $img
        | del(.taskDefinitionArn, .revision, .status, .requiresAttributes, .compatibilities,
              .registeredAt, .registeredBy, .deregisteredAt)' > "/tmp/$family.json"
  new_arn=$(aws ecs register-task-definition --cli-input-json "file:///tmp/$family.json" \
    --query taskDefinition.taskDefinitionArn --output text)
  aws ecs update-service --cluster "$cluster" --service "$svc" --task-definition "$new_arn" >/dev/null
  echo "rolled $svc -> $new_arn"
done

if [ "${DRY_RUN:-0}" != "1" ]; then
  for svc in $services; do
    aws ecs wait services-stable --cluster "$cluster" --services "$svc"
    echo "$svc stable"
  done
fi

if [ -d "$web_dist" ]; then
  # Hashed assets: long cache. index.html: no cache, so a new release is picked up at once.
  run aws s3 sync "$web_dist" "s3://$WEB_BUCKET" --delete --exclude index.html \
    --cache-control "public,max-age=31536000,immutable"
  run aws s3 cp "$web_dist/index.html" "s3://$WEB_BUCKET/index.html" --cache-control "no-cache"
  run aws cloudfront create-invalidation --distribution-id "$CF_DISTRIBUTION_ID" --paths "/index.html"
else
  echo "no $web_dist directory — web upload skipped"
fi

echo "== done: $env_name now runs $tag =="
