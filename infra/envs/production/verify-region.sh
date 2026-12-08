#!/usr/bin/env bash
# T-0024 acceptance: "All resources in a KSA region, verified by listing them".
# Lists every resource tagged Environment=production in EVERY enabled region of the production account and
# fails if any is outside the KSA region — except the allowed, data-free items:
#   - ACM certificate in us-east-1 (CloudFront requires it there)
#   - CloudFront distribution (global service)
# Usage (production credentials, read-only is enough):
#   infra/envs/production/verify-region.sh <ksa-region-code>
# Needs: aws CLI v2, jq. Exit 0 = all good.
set -euo pipefail

ksa="${1:?usage: verify-region.sh <ksa-region-code>}"
fail=0
total=0

regions=$(aws ec2 describe-regions --query 'Regions[].RegionName' --output text)
for r in $regions; do
  arns=$(aws resourcegroupstaggingapi get-resources --region "$r" \
           --tag-filters Key=Environment,Values=production \
           --query 'ResourceTagMappingList[].ResourceARN' --output json | jq -r '.[]')
  [ -z "$arns" ] && continue
  while IFS= read -r arn; do
    total=$((total + 1))
    if [ "$r" = "$ksa" ]; then continue; fi
    case "$arn" in
      arn:aws:acm:us-east-1:*) echo "allowed  $r  $arn  (CloudFront certificate, no data)" ;;
      arn:aws:cloudfront::*)   echo "allowed  $r  $arn  (global CDN for the public web bundle)" ;;
      *) echo "OUTSIDE  $r  $arn"; fail=1 ;;
    esac
  done <<< "$arns"
done

echo "checked $total tagged resources across: $regions"
if [ "$fail" -ne 0 ]; then echo "FAIL: production resources outside $ksa"; exit 1; fi
echo "OK: every production resource is in $ksa (or in the allowed list)"
