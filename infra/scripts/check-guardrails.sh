#!/usr/bin/env bash
# Offline guardrail checks for infra/ (no cloud access needed). Exit 1 on the first class of violation
# found, listing every hit. Usage: infra/scripts/check-guardrails.sh [infra-dir]   (default: infra)
#
# What it enforces (CONSTRAINTS §4/§6, ADR-0004, PDPL Phase 1):
#   G1 staging is declared synthetic-only and its region is UAE (me-central-1) or a listed KSA code
#   G2 no connector secret (HR system / ClickUp / Drive) is declared or referenced in staging
#   G3 staging seed data may only come from a path containing "synthetic"
#   G4 no secret material in infra files (AWS keys, private keys, literal passwords incl. *PASSWORD
#      container env values and credentials inside URLs)
#   G5 no state, tfvars or backend.hcl files inside infra/ (they stay on the operator machine)
#   G6 encryption at rest: RDS storage_encrypted, every S3 bucket has an SSE config,
#      every CloudWatch log group has a KMS key
#   G7 production (+ the modules it consumes): no cross-region backup copy / S3 or RDS replication, no
#      non-KSA region literal in its variables, no second provider region (only the us_east_1 certificate
#      alias), no resource-level region override
#   G8 every AWS Backup vault and SNS topic is encrypted with a KMS key
#   G9 production: Multi-AZ DB, deletion protection, not synthetic, vault lock; ECS exec never on
#   G10 no personal data from the DB into logs (log_error_verbosity terse, log_min_error_statement panic,
#       no log_statement all/mod) and every kms:Decrypt on the data key has a kms:ViaService condition
set -uo pipefail

root="${1:-infra}"
fail=0
say() { printf '%s\n' "$*"; }
bad() { say "FAIL $1: $2"; fail=1; }

tf_files() { find "$root" -name '*.tf' -not -path '*/.terraform/*' "$@"; }

staging="$root/envs/staging"
production="$root/envs/production"

# --- G1 ---
if [ -d "$staging" ]; then
  grep -Eq 'synthetic_data_only[[:space:]]*=[[:space:]]*true' "$staging"/*.tf \
    || bad G1 "staging does not set synthetic_data_only = true"
  grep -Eq 'DataClassification[[:space:]]*=[[:space:]]*"synthetic-only"' "$staging"/*.tf \
    || bad G1 "staging resources are not tagged DataClassification = synthetic-only"
  grep -Eq 'default[[:space:]]*=[[:space:]]*"me-central-1"' "$staging/variables.tf" \
    || bad G1 "staging aws_region default is not me-central-1"
fi

# --- G2 ---
if [ -d "$staging" ]; then
  # find + grep (not grep --include): works with GNU and BusyBox grep alike.
  hits=$(find "$staging" -type f \( -name '*.tf' -o -name '*.tfvars*' -o -name '*.hcl*' \) \
           -not -path '*/.terraform/*' -exec grep -nHEi '(connectors/|jisr|clickup|google_?drive|drive_api)' {} + 2>/dev/null || true)
  [ -z "$hits" ] || bad G2 "connector reference in staging:
$hits"
fi

# --- G3 ---
if [ -d "$staging" ]; then
  hits=$(find "$staging" "$root/deploy" -type f -not -path '*/.terraform/*' -not -name '.terraform.lock.hcl' \
           -exec grep -nHEi 'seed' {} + 2>/dev/null | grep -vi 'synthetic' || true)
  [ -z "$hits" ] || bad G3 "seed reference without 'synthetic' in staging/deploy:
$hits"
fi

# --- G4 ---
hits=$(find "$root" -type f -not -path '*/.terraform/*' -not -name '.terraform.lock.hcl' \
         -not -name 'check-guardrails.sh' -not -name 'test-guardrails.sh' \
         -exec grep -nHE '(AKIA|ASIA)[A-Z0-9]{16}|-----BEGIN [A-Z ]*PRIVATE KEY-----|(password|secret_string|secret_key)[[:space:]]*=[[:space:]]*"[^"$]+"|"[A-Z_]*PASSWORD"[[:space:]]*,[[:space:]]*value[[:space:]]*=[[:space:]]*"[^"$]+"|://[^:/"$<[:space:]]+:[^@"$<[:space:]]+@' {} + 2>/dev/null || true)
[ -z "$hits" ] || bad G4 "possible secret material:
$hits"

# --- G5 ---
hits=$(find "$root" -not -path '*/.terraform/*' \( -name '*.tfstate' -o -name '*.tfstate.*' \
         -o -name '*.tfvars' -o -name 'backend.hcl' -o -name '*.tfplan' \) -print 2>/dev/null || true)
if [ -n "$hits" ] && command -v git >/dev/null 2>&1; then
  # Present on disk is fine (operator machine); tracked by git is not.
  tracked=""
  for f in $hits; do
    if git ls-files --error-unmatch "$f" >/dev/null 2>&1; then tracked="$tracked $f"; fi
  done
  [ -z "$tracked" ] || bad G5 "operator-only files tracked by git:$tracked"
elif [ -n "$hits" ]; then
  say "SKIP G5: git not available here — operator-only files exist on disk, their git status was not checked"
fi

# --- G6 ---
for f in $(tf_files); do
  if grep -q 'resource "aws_db_instance"' "$f" && ! grep -Eq 'storage_encrypted[[:space:]]*=[[:space:]]*true' "$f"; then
    bad G6 "$f: aws_db_instance without storage_encrypted = true"
  fi
  # every log group block must contain kms_key_id
  awk -v file="$f" '
    /resource "aws_cloudwatch_log_group"/ { inlg=1; haskms=0; depth=0 }
    inlg { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m; if ($0 ~ /kms_key_id/) haskms=1;
           if (depth==0 && (n>0||m>0)) { if (!haskms) { print "FAIL G6: " file ": log group without kms_key_id"; bad=1 } inlg=0 } }
    END { exit bad }' "$f" || fail=1
done
buckets=$(tf_files -exec grep -ho 'resource "aws_s3_bucket" "[a-z_0-9]*"' {} + | sed -E 's/.*"([a-z_0-9]+)"$/\1/' | sort -u)
for b in $buckets; do
  tf_files -exec grep -l "resource \"aws_s3_bucket_server_side_encryption_configuration\" \"$b\"" {} + >/dev/null 2>&1 \
    || bad G6 "S3 bucket '$b' has no server-side encryption configuration"
done

# --- G7 ---
if [ -d "$production" ]; then
  # Everything production consumes: its root, the monitoring module and the shared modules.
  g7_dirs="$production $root/monitoring $root/modules"
  # (a) No copy / replication of data to another vault, bucket, DB or region.
  hits=$(find $g7_dirs -type f -name '*.tf' -not -path '*/.terraform/*' \
           -exec grep -nHE 'copy_action|destination_vault_arn|aws_s3_bucket_replication_configuration|aws_db_instance_automated_backups_replication|replicate_source_db|aws_rds_global_cluster|global_cluster_identifier' {} + 2>/dev/null \
           | grep -vE ':[0-9]+:[[:space:]]*#' || true)
  [ -z "$hits" ] || bad G7 "cross-region copy/replication declared (data must stay in KSA):
$hits"
  # (b) No non-KSA region code literal in production variables (defaults / allow-lists).
  grep -qE '"(me-central-1|me-south-1|(us|eu|ap|ca|sa|af|il|mx)-[a-z]+-[0-9])"' "$production/variables.tf" 2>/dev/null \
    && bad G7 "production variables.tf mentions a non-KSA region"
  # (b2) The committed non-KSA deny-list exists in variables.tf and verify-region.sh uses the same one.
  denyre=$(sed -n 's/^[[:space:]]*non_ksa_region_regex[[:space:]]*=[[:space:]]*"\(.*\)"[[:space:]]*$/\1/p' "$production/variables.tf" 2>/dev/null)
  if [ -z "$denyre" ]; then
    bad G7 "production variables.tf must define local non_ksa_region_regex (hard deny-list of non-KSA regions)"
  elif ! grep -qF "non_ksa_region_regex='$denyre'" "$production/verify-region.sh" 2>/dev/null; then
    bad G7 "verify-region.sh must use the same non_ksa_region_regex as production variables.tf"
  fi
  grep -qF '!can(regex(local.non_ksa_region_regex, var.aws_region))' "$production/variables.tf" 2>/dev/null \
    || bad G7 "production aws_region must be validated against local.non_ksa_region_regex"
  # (c) Only one region per environment: the only extra provider is the data-free us_east_1 alias (CloudFront
  #     certificate) pinned to us-east-1; no resource-level `region =` override (AWS provider v6) other than the
  #     environment's own region.
  for f in $(find $g7_dirs -type f -name '*.tf' -not -path '*/.terraform/*'); do
    awk -v file="$f" '
      /^[[:space:]]*#/ { next }
      /^[[:space:]]*provider[[:space:]]+"aws"/ { inp=1; depth=0; alias=""; reg=""; regvar=""; start=NR }
      {
        if (inp) {
          n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m
          if (match($0, /alias[[:space:]]*=[[:space:]]*"[^"]*"/)) { a=substr($0,RSTART,RLENGTH); sub(/^[^"]*"/,"",a); sub(/"$/,"",a); alias=a }
          if (match($0, /region[[:space:]]*=[[:space:]]*"[^"]*"/)) { r=substr($0,RSTART,RLENGTH); sub(/^[^"]*"/,"",r); sub(/"$/,"",r); reg=r }
          else if (match($0, /region[[:space:]]*=[[:space:]]*[a-z]/) && $0 !~ /region[[:space:]]*=[[:space:]]*var\.aws_region/) regvar=$0
          if (depth<=0 && (n>0||m>0)) {
            if (alias != "" && alias != "us_east_1") { print "FAIL G7: " file ":" start ": extra aws provider alias \"" alias "\" (a second region)"; bad=1 }
            if (reg != "" && !(alias=="us_east_1" && reg=="us-east-1")) { print "FAIL G7: " file ":" start ": aws provider pinned to region " reg; bad=1 }
            if (regvar != "") { print "FAIL G7: " file ":" start ": aws provider region must be var.aws_region:" regvar; bad=1 }
            inp=0
          }
          next
        }
        if ($0 ~ /^[[:space:]]*region[[:space:]]*=/ && $0 !~ /=[[:space:]]*(var\.aws_region|local\.region|data\.aws_region\.current\.region)[[:space:]]*(#.*)?$/) {
          print "FAIL G7: " file ":" NR ": region override outside the environment region:" $0; bad=1
        }
      }
      END { exit bad }' "$f" || fail=1
  done
fi

# --- G9 --- production safety flags (T-0024)
if [ -d "$production" ]; then
  for want in 'db_multi_az[[:space:]]*=[[:space:]]*true' 'db_deletion_protection[[:space:]]*=[[:space:]]*true' \
              'synthetic_data_only[[:space:]]*=[[:space:]]*false' 'backup_vault_lock[[:space:]]*=[[:space:]]*true' \
              'environment[[:space:]]*=[[:space:]]*"production"'; do
    grep -Eq "$want" "$production/main.tf" || bad G9 "production/main.tf must set: $want"
  done
  hits=$(find "$root/modules" "$production" -type f -name '*.tf' -not -path '*/.terraform/*' \
           -exec grep -nHE 'enable_execute_command[[:space:]]*=[[:space:]]*true' {} + 2>/dev/null || true)
  [ -z "$hits" ] || bad G9 "ECS exec (shell into containers) must stay off:
$hits"
  # Break-glass psql task: credentials only via secrets.valueFrom, and no log driver (query output = personal data).
  bg="$production/break_glass.tf"
  if [ -f "$bg" ]; then
    grep -q 'logConfiguration[[:space:]]*=' "$bg" && bad G9 "break-glass task must not have a logConfiguration (query output would reach CloudWatch)"
    grep -Eq 'name[[:space:]]*=[[:space:]]*"PGPASSWORD",[[:space:]]*valueFrom' "$bg" \
      || bad G9 "break-glass task must get PGPASSWORD from secrets valueFrom"
    grep -Eq 'name[[:space:]]*=[[:space:]]*"PGPASSWORD",[[:space:]]*value[[:space:]]*=' "$bg" \
      && bad G9 "break-glass task sets PGPASSWORD as a plain environment value"
    awk '/data "aws_iam_policy_document" "break_glass" \{/,/^}/' "$bg" | grep -q 'secretsmanager:GetSecretValue' \
      && bad G9 "the human break-glass role must not read secrets itself"
  fi
  # Exec session output must not be logged anywhere.
  grep -Eq 'logging[[:space:]]*=[[:space:]]*"NONE"' "$root/modules/platform/ecs.tf" \
    || bad G9 "ECS cluster execute_command_configuration logging must be NONE"
fi

# --- G8 --- backups + alerts encrypted with KMS (T-0015)
for f in $(tf_files); do
  awk -v file="$f" '
    /resource "aws_backup_vault" / { inb=1; want="kms_key_arn"; has=0; depth=0 }
    /resource "aws_sns_topic" /    { inb=1; want="kms_master_key_id"; has=0; depth=0 }
    inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m; if (index($0, want)) has=1;
          if (depth==0 && (n>0||m>0)) { if (!has) { print "FAIL G8: " file ": " want " missing (backup vault / alert topic must use KMS)"; bad=1 } inb=0 } }
    END { exit bad }' "$f" || fail=1
done

# --- G10 --- no personal data from the database into logs; data key only via a named service
for f in $(tf_files); do
  if grep -q 'resource "aws_db_parameter_group"' "$f"; then
    grep -Eq 'name[[:space:]]*=[[:space:]]*"log_error_verbosity"' "$f" \
      && grep -A1 -E '"log_error_verbosity"' "$f" | grep -Eq 'value[[:space:]]*=[[:space:]]*"terse"' \
      || bad G10 "$f: DB parameter group must set log_error_verbosity = terse (error DETAIL carries row values)"
    grep -A1 -E '"log_min_error_statement"' "$f" | grep -Eq 'value[[:space:]]*=[[:space:]]*"panic"' \
      || bad G10 "$f: DB parameter group must set log_min_error_statement = panic (failing SQL may embed values)"
    grep -A1 -E '"log_statement"' "$f" | grep -Eq 'value[[:space:]]*=[[:space:]]*"(all|mod)"' \
      && bad G10 "$f: log_statement all/mod would log statement values"
  fi
done
# Every IAM statement granting kms:Decrypt on the data key carries a kms:ViaService condition.
for f in $(tf_files); do
  awk -v file="$f" '
    /statement[[:space:]]*\{/ || /content[[:space:]]*\{/ { if (!inst) { inst=1; depth=0; dec=0; via=0; datak=0; start=NR } }
    inst { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m;
           if ($0 ~ /kms:Decrypt"/) dec=1; if ($0 ~ /aws_kms_key\.data\.arn/) datak=1; if ($0 ~ /kms:ViaService/) via=1;
           if (depth<=0 && (n>0||m>0)) { if (dec && datak && !via) { print "FAIL G10: " file ":" start ": kms:Decrypt on the data key without kms:ViaService"; bad=1 } inst=0 } }
    END { exit bad }' "$f" || fail=1
done

if [ "$fail" -eq 0 ]; then say "guardrails: all checks passed ($root)"; fi
exit "$fail"
