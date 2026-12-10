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
#   G6 encryption at rest, per resource block: every RDS instance/cluster has a literal storage_encrypted = true,
#      every S3 bucket has an SSE config in the same directory that references it, every CloudWatch log group
#      has a KMS key
#   G7 production (+ the modules it consumes): no cross-region backup copy / S3 or RDS replication, no
#      non-KSA region literal in its variables, no second provider region (only the us_east_1 certificate
#      alias), no resource-level region override
#   G8 every AWS Backup vault and SNS topic is encrypted with a KMS key
#   G9 ECS exec is a literal false everywhere; production: Multi-AZ DB, deletion protection, not synthetic,
#      vault lock, break-glass task rules
#   G10 no personal data from the DB into logs (log_error_verbosity terse, log_min_error_statement panic,
#       no log_statement all/mod) and every kms:Decrypt on the data key (module, module output or variable
#       reference) has a kms:ViaService condition
#   G11 bootstrap-migrate task: every credential via secrets.valueFrom (never a plain env value), no task role,
#       entryPoint set, no PG*/SSL/log-level env; it runs ONLY through its Terraform state machine (pinned
#       task-definition revision, no Overrides, no input paths); the deploy role has no ecs:RunTask, no PassRole
#       on the bootstrap execution role, and states: grants only on that state machine with actions allow-listed
#       to StartExecution / DescribeExecution / DescribeStateMachine (no wildcard); no RunTask grant on any
#       family wildcard; no RunTask --overrides in infra docs/scripts
#   G12 app containers (api/worker task definitions in ecs.tf, bootstrap task) run as user "65532:65532" = the
#       USER of backend/Dockerfile; the deploy builds linux/amd64 images and checks the same user (T-0053)
#   G13 the migrator DB URL (app/migrator-database-url, role app_migrator) is reachable ONLY by the bootstrap task:
#       no Allow statement outside bootstrap.tf's bootstrap_execution policy names it; no Allow on every app/*
#       secret at once (for-loop / values() / splat / wildcard ARN); no container outside bootstrap.tf maps it;
#       execution roles are per service and the deploy role passes only local.deploy_services roles; production
#       alerts on any other read (T-0063)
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
         -exec grep -nHE '(AKIA|ASIA)[A-Z0-9]{16}|-----BEGIN [A-Z ]*PRIVATE KEY-----|(password|secret_string|secret_string_wo|secret_key)[[:space:]]*=[[:space:]]*"[^"$]+"|"[A-Z_]*PASSWORD"[[:space:]]*,[[:space:]]*value[[:space:]]*=[[:space:]]*"[^"$]+"|://[^:/"$<[:space:]]+:[^@"$<[:space:]]+@' {} + 2>/dev/null || true)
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

# --- G6 --- checked per resource BLOCK (not "somewhere in the file") and per Terraform directory (T-0047)
# block_require <file> <gate> <resource-type ERE> <required ERE> <message>: every block of that resource type
# must contain a non-comment line matching <required ERE>.
block_require() {
  awk -v file="$1" -v gate="$2" -v rt="$3" -v want="$4" -v msg="$5" '
    /^[[:space:]]*#/ { next }
    !inb && $0 ~ ("^[[:space:]]*resource[[:space:]]+\"(" rt ")\"[[:space:]]+\"") { inb=1; depth=0; has=0; start=NR }
    inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m; if ($0 ~ want) has=1;
          if (depth<=0 && (n>0||m>0)) { if (!has) { print "FAIL " gate ": " file ":" start ": " msg; bad=1 } inb=0 } }
    END { exit bad }' "$1"
}
for f in $(tf_files); do
  # literal true only: a variable could be false in one environment
  block_require "$f" G6 'aws_db_instance|aws_rds_cluster' 'storage_encrypted[[:space:]]*=[[:space:]]*true([[:space:]]|#|$)' \
    "database without storage_encrypted = true (literal)" || fail=1
  block_require "$f" G6 'aws_cloudwatch_log_group' 'kms_key_id[[:space:]]*=' "log group without kms_key_id" || fail=1
done
# Every aws_s3_bucket needs an SSE configuration IN THE SAME DIRECTORY that references it
# (bucket = aws_s3_bucket.<name>.id|bucket); a same-named SSE config in another module does not count.
for dir in $(tf_files -exec dirname {} \; | sort -u); do
  buckets=$(cat "$dir"/*.tf | grep -v '^[[:space:]]*#' | grep -o 'resource "aws_s3_bucket" "[a-zA-Z_0-9-]*"' \
              | sed -E 's/.*"([a-zA-Z_0-9-]+)"$/\1/' | sort -u)
  [ -n "$buckets" ] || continue
  sse=$(awk '/^[[:space:]]*#/ { next }
             /resource "aws_s3_bucket_server_side_encryption_configuration"/ { ins=1; d=0 }
             ins { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m; print; if (d<=0 && (n>0||m>0)) ins=0 }' "$dir"/*.tf)
  for b in $buckets; do
    # here-string, not a pipe: with pipefail, `printf | grep -q` can report SIGPIPE as a failure
    grep -Eq "bucket[[:space:]]*=[[:space:]]*aws_s3_bucket\\.$b\\.(id|bucket)([^a-zA-Z_0-9-]|\$)" <<<"$sse" \
      || bad G6 "$dir: S3 bucket '$b' has no server-side encryption configuration referencing aws_s3_bucket.$b in the same directory"
  done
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

# --- G9 --- ECS exec (shell into containers) off everywhere. Only a LITERAL false is accepted: `= true`,
# `= var.x`, `= local.x` or a conditional could switch it on in one environment (T-0047). The break-glass
# task gets exec per RunTask call, not through this attribute.
hits=$(tf_files -exec grep -nHE 'enable_execute_command[[:space:]]*=' {} + 2>/dev/null \
         | grep -vE ':[0-9]+:[[:space:]]*#' \
         | grep -vE 'enable_execute_command[[:space:]]*=[[:space:]]*false[[:space:]]*(#.*)?$' || true)
[ -z "$hits" ] || bad G9 "ECS exec must be a literal false (not true, a variable or an expression):
$hits"

# --- G9 --- production safety flags (T-0024)
if [ -d "$production" ]; then
  for want in 'db_multi_az[[:space:]]*=[[:space:]]*true' 'db_deletion_protection[[:space:]]*=[[:space:]]*true' \
              'synthetic_data_only[[:space:]]*=[[:space:]]*false' 'backup_vault_lock[[:space:]]*=[[:space:]]*true' \
              'environment[[:space:]]*=[[:space:]]*"production"'; do
    grep -Eq "$want" "$production/main.tf" || bad G9 "production/main.tf must set: $want"
  done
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
# Every IAM statement granting kms:Decrypt (or kms:Decrypt* / kms:*) on the data key carries a kms:ViaService
# condition. The data key is referenced as aws_kms_key.data.arn inside modules/platform, and as
# module.<x>.kms_data_key_arn / var.kms_data_key_arn in environment roots and other modules (T-0047).
# Known exception (reviewed, own follow-up): the AWS Backup service role statement "BackupServiceDataKey"
# in monitoring/backup.tf — AWS Backup calls KMS through several services; a wrong ViaService list would
# silently break backups. It is the ONLY allowed exception and is printed on every run.
for f in $(tf_files); do
  awk -v file="$f" '
    /^[[:space:]]*#/ { next }
    /statement[[:space:]]*\{/ || /content[[:space:]]*\{/ { if (!inst) { inst=1; depth=0; dec=0; via=0; datak=0; sid=""; start=NR } }
    inst { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m;
           if ($0 ~ /"kms:(Decrypt\*?|\*)"/) dec=1;
           if ($0 ~ /aws_kms_key\.data\.arn|kms_data_key_arn/) datak=1;
           if ($0 ~ /kms:ViaService/) via=1;
           if (match($0, /sid[[:space:]]*=[[:space:]]*"[^"]*"/)) { s=substr($0,RSTART,RLENGTH); sub(/^[^"]*"/,"",s); sub(/"$/,"",s); sid=s }
           if (depth<=0 && (n>0||m>0)) {
             if (dec && datak && !via) {
               if (sid == "BackupServiceDataKey" && file ~ /(^|\/)monitoring\/backup\.tf$/)
                 print "NOTE G10: " file ":" start ": exception BackupServiceDataKey (AWS Backup role, follow-up open)"
               else { print "FAIL G10: " file ":" start ": kms:Decrypt on the data key without kms:ViaService"; bad=1 }
             }
             inst=0 } }
    END { exit bad }' "$f" || fail=1
done

# --- G11 --- one-off bootstrap-migrate task (T-0049): credentials only via secrets.valueFrom, no AWS
# credentials in the container, RunTask only on that family, never RunTask overrides in our docs/scripts.
bs="$root/modules/platform/bootstrap.tf"
if [ -f "$bs" ]; then
  for n in DB_MASTER_USER DB_MASTER_PASSWORD APP_USER_PASSWORD APP_WORKER_PASSWORD APP_MIGRATOR_PASSWORD DATABASE_MIGRATOR_URL; do
    grep -Eq "\\{[[:space:]]*name[[:space:]]*=[[:space:]]*\"$n\",[[:space:]]*valueFrom[[:space:]]*=" "$bs" \
      || bad G11 "bootstrap task must get $n from secrets valueFrom"
  done
  hits=$(grep -nE 'name[[:space:]]*=[[:space:]]*"[A-Z_]*(PASSWORD|SECRET|TOKEN|URL|USER)[A-Z_]*",[[:space:]]*value[[:space:]]*=' "$bs" || true)
  [ -z "$hits" ] || bad G11 "bootstrap task sets a credential as a plain environment value:
$hits"
  # Image contract (review S2): libpq/TLS/log-level knobs are never set by the task; the binary is the entryPoint.
  hits=$(grep -nE 'name[[:space:]]*=[[:space:]]*"(PG[A-Z_]*|[A-Z_]*SSL[A-Z_]*|LOG_LEVEL|RUST_LOG)"' "$bs" || true)
  [ -z "$hits" ] || bad G11 "bootstrap task sets a PG*/SSL/log-level variable (host, TLS and log level are fixed in the binary):
$hits"
  grep -Eq 'entryPoint[[:space:]]*=[[:space:]]*\[var\.bootstrap_migrate_entrypoint\]' "$bs" \
    || bad G11 "bootstrap task must set entryPoint = [var.bootstrap_migrate_entrypoint] (overrides cannot change it)"
  awk '/^[[:space:]]*#/ { next }
       /resource "aws_ecs_task_definition" "bootstrap_migrate"/ { inb=1; d=0 }
       inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m; if ($0 ~ /task_role_arn[[:space:]]*=/) found=1; if (d<=0 && (n>0||m>0)) inb=0 }
       END { exit found ? 1 : 0 }' "$bs" \
    || bad G11 "bootstrap task must have no task_role_arn (the container gets no AWS credentials)"
  # Review B1: the state machine runs the exact Terraform revision, with constant parameters only.
  grep -Eq 'TaskDefinition[[:space:]]*=[[:space:]]*aws_ecs_task_definition\.bootstrap_migrate\[0\]\.arn' "$bs" \
    || bad G11 "bootstrap state machine must run TaskDefinition = aws_ecs_task_definition.bootstrap_migrate[0].arn (pinned revision)"
  # Any ".$" key (a value taken from the execution input/context) except the exit-code ResultSelector.
  hits=$(grep -nE '^[^#]*(Overrides|"[A-Za-z]+\.\$")' "$bs" | grep -vE '"ExitCode\.\$"[[:space:]]*=[[:space:]]*"\$\.Containers\[0\]\.ExitCode"' || true)
  [ -z "$hits" ] || bad G11 "bootstrap state machine takes Overrides or reads its execution input:
$hits"
fi
# Review S1: production may exclude the bootstrap execution role from the secret-read alert ONLY while the two
# bootstrap rules (run outside the state machine / definition changed) exist and mail the alerts topic.
bg="$production/break_glass.tf"
if [ -f "$bg" ] && grep -q 'bootstrap_exec_role' "$bg"; then
  for r in bootstrap_run_outside_state_machine bootstrap_definition_changed; do
    grep -Eq "resource \"aws_cloudwatch_event_rule\" \"$r\"" "$bg" \
      || bad G11 "production excludes the bootstrap execution role from secret alerts but rule $r is missing"
    grep -Eq "=[[:space:]]*aws_cloudwatch_event_rule\\.$r\\.name" "$bg" \
      || bad G11 "production rule $r has no alert target"
  done
fi
# Every ecs:RunTask grant names one task definition (never task-definition/* or "*"). The deploy role has NO
# ecs:RunTask and no PassRole on the bootstrap execution role; its only bootstrap grants are on the bootstrap state
# machine, and its states: actions are allow-listed to StartExecution, DescribeExecution and DescribeStateMachine
# (PR #107 G11-A: no write action, no wildcard). In bootstrap.tf, RunTask is the pinned revision only.
for f in $(tf_files); do
  awk -v file="$f" -v deploy="$([ "${f##*/}" = deploy_role.tf ] && echo 1 || echo 0)" \
      -v boot="$([ "${f##*/}" = bootstrap.tf ] && echo 1 || echo 0)" '
    /^[[:space:]]*#/ { next }
    /statement[[:space:]]*\{/ || /content[[:space:]]*\{/ { if (!inst) { inst=1; depth=0; run=0; wide=0; pin=0; sfn=0; sm=0; pass=0; sfnbad=""; start=NR } }
    inst { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m;
           # PR #107 G11-A: the deploy role only starts and READS the state machine. Allow-list its states: actions
           # (exact names; any wildcard such as states:* or states:Describe* is not on the list and fails).
           if (deploy==1) { s=$0; while (match(s, /"states:[^"]*"/)) { a=substr(s, RSTART+8, RLENGTH-9);
             if (a!="StartExecution" && a!="DescribeExecution" && a!="DescribeStateMachine") sfnbad=sfnbad " states:" a;
             s=substr(s, RSTART+RLENGTH) } }
           if ($0 ~ /"ecs:RunTask"|"ecs:StartTask"|"ecs:\*"/ || $0 ~ /actions[[:space:]]*=[[:space:]]*\["\*"\]/) run=1;
           if ($0 ~ /task-definition\/\*|resources[[:space:]]*=[[:space:]]*\["\*"\]/) wide=1;
           if ($0 ~ /resources[[:space:]]*=[[:space:]]*\[aws_ecs_task_definition\.bootstrap_migrate\[0\]\.arn\]/) pin=1;
           if ($0 ~ /"states:/) sfn=1;
           if ($0 ~ /aws_sfn_state_machine\.bootstrap_migrate\[0\]/) sm=1;
           if ($0 ~ /bootstrap_execution|bootstrap-exec/) pass=1;
           if (depth<=0 && (n>0||m>0)) {
             if (run && wide) { print "FAIL G11: " file ":" start ": ecs:RunTask on any task definition"; bad=1 }
             else if (run && deploy==1) { print "FAIL G11: " file ":" start ": deploy role must not ecs:RunTask (use the bootstrap state machine)"; bad=1 }
             else if (run && boot==1 && !pin) { print "FAIL G11: " file ":" start ": bootstrap RunTask must be the pinned revision aws_ecs_task_definition.bootstrap_migrate[0].arn"; bad=1 }
             if (deploy==1 && pass) { print "FAIL G11: " file ":" start ": deploy role must not reference the bootstrap execution role"; bad=1 }
             if (deploy==1 && sfn && (wide || !sm)) { print "FAIL G11: " file ":" start ": deploy role states:* only on the bootstrap state machine"; bad=1 }
             if (sfnbad != "") { print "FAIL G11: " file ":" start ": deploy role states: actions must be StartExecution, DescribeExecution or DescribeStateMachine (got" sfnbad ")"; bad=1 }
             inst=0 } }
    END { exit bad }' "$f" || fail=1
done
# Our runbooks/scripts never pass RunTask overrides (they would put values into CloudTrail for 400 days).
hits=$(find "$root" -type f \( -name '*.sh' -o -name '*.md' -o -name '*.yml' \) -not -path '*/.terraform/*' \
         -not -name 'check-guardrails.sh' -not -name 'test-guardrails.sh' \
         -exec grep -nHE 'run-task.*--overrides|--overrides.*run-task|RunTask.*overrides' {} + 2>/dev/null || true)
[ -z "$hits" ] || bad G11 "ecs run-task with --overrides (secrets would land in CloudTrail):
$hits"

# --- G12 --- one container user for every app image (T-0053): the task definitions must say what the image says.
want_user='"65532:65532"'
grep -q 'FROM .* AS runtime-base' "$root/../backend/Dockerfile" 2>/dev/null \
  && ! grep -Eq '^USER 65532:65532$' "$root/../backend/Dockerfile" \
  && bad G12 "backend/Dockerfile USER is not 65532:65532 (task definitions and the deploy checks assume it)"
for f in "$root/modules/platform/ecs.tf" "$root/modules/platform/bootstrap.tf"; do
  [ -f "$f" ] || continue
  hits=$(grep -nE '^[^#]*[[:space:]]user[[:space:]]*=' "$f" | grep -vF "= $want_user" || true)
  [ -z "$hits" ] || bad G12 "container user must be $want_user (image USER) in $f:
$hits"
  grep -Eq "^[^#]*[[:space:]]user[[:space:]]*=[[:space:]]*$want_user" "$f" \
    || bad G12 "$f: container definition without user = $want_user"
done
# The deploy builds for the task definitions' architecture.
if [ -f "$root/deploy/build-images.sh" ]; then
  grep -q -- '--platform linux/amd64' "$root/deploy/build-images.sh" \
    || bad G12 "deploy/build-images.sh must build --platform linux/amd64 (task definitions run X86_64)"
fi

# --- G13 --- migrator URL only for the bootstrap task (T-0063, issue 2026-12-10_0030)
mig='app/migrator-database-url|migrator[-_]database[-_]url|migrator_url'
for f in $(tf_files); do
  awk -v file="$f" -v mig="$mig" -v boot="$([ "${f##*/}" = bootstrap.tf ] && echo 1 || echo 0)" '
    /^[[:space:]]*#/ { next }
    /^data "aws_iam_policy_document" "/ { doc=$0 }
    /statement[[:space:]]*\{/ || /content[[:space:]]*\{/ { if (!inst) { inst=1; depth=0; deny=0; m=0; all=0; gsv=0; start=NR } }
    inst { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); depth+=n-c;
           if ($0 ~ /effect[[:space:]]*=[[:space:]]*"Deny"/) deny=1;
           if ($0 ~ mig) m=1;
           if ($0 ~ /"secretsmanager:(GetSecretValue|\*)"|"\*"\]/) gsv=1;
           if ($0 ~ /for[[:space:]]+[a-z_]+(,[[:space:]]*[a-z_]+)?[[:space:]]+in[[:space:]]+aws_secretsmanager_secret\.app|values\(aws_secretsmanager_secret\.app\)|aws_secretsmanager_secret\.app\[\*\]|secret:[^"]*\/app\/\*|secret:\*/) all=1;
           if (depth<=0 && (n>0||c>0)) {
             if (m && !deny && !(boot==1 && doc ~ /"bootstrap_execution"/)) { print "FAIL G13: " file ":" start ": Allow statement names the migrator URL outside the bootstrap execution policy"; bad=1 }
             if (all && gsv && !deny) { print "FAIL G13: " file ":" start ": secret read on every app/* secret at once (would include the migrator URL)"; bad=1 }
             inst=0 } }
    END { exit bad }' "$f" || fail=1
  # Container definitions: only bootstrap.tf may map the migrator URL into a container.
  if [ "${f##*/}" != bootstrap.tf ]; then
    hits=$(grep -nE '^[^#]*valueFrom[^#]*('"$mig"')' "$f" || true)
    [ -z "$hits" ] || bad G13 "a container outside bootstrap.tf gets the migrator URL:
$f: $hits"
  fi
done
ecs="$root/modules/platform/ecs.tf"
if [ -f "$ecs" ]; then
  awk '/^[[:space:]]*#/ { next } /resource "aws_iam_role" "execution"/ { inb=1; d=0 }
       inb { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); d+=n-c; if ($0 ~ /for_each[[:space:]]*=/) fe=1; if (d<=0 && (n>0||c>0)) inb=0 }
       END { exit fe ? 0 : 1 }' "$ecs" \
    || bad G13 "ecs.tf: aws_iam_role.execution must be one role per service (for_each), not one shared role"
  grep -Eq 'execution_role_arn[[:space:]]*=[[:space:]]*aws_iam_role\.execution\[each\.key\]\.arn' "$ecs" \
    || bad G13 "ecs.tf: each service task definition must use its own execution role (aws_iam_role.execution[each.key])"
  grep -Eq 'sid[[:space:]]*=[[:space:]]*"NeverTheMigratorUrl"' "$ecs" \
    || bad G13 "ecs.tf: service execution roles must carry the explicit Deny NeverTheMigratorUrl"
fi
dr="$root/modules/platform/deploy_role.tf"
if [ -f "$dr" ]; then
  awk '/^[[:space:]]*#/ { next }
       /statement[[:space:]]*\{/ { if (!inst) { inst=1; d=0; pass=0; ok=0; loose=0; start=NR } }
       inst { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); d+=n-c;
              if ($0 ~ /"iam:PassRole"|"iam:\*"/) pass=1;
              if ($0 ~ /local\.deploy_services/) ok=1;
              if ($0 ~ /for[[:space:]]+[a-z_]+(,[[:space:]]*[a-z_]+)?[[:space:]]+in[[:space:]]+aws_iam_role\.|values\(aws_iam_role\.|aws_iam_role\.[a-z_]+\[\*\]|role\/\*|resources[[:space:]]*=[[:space:]]*\["\*"\]/) loose=1;
              if (d<=0 && (n>0||c>0)) {
                if (pass && (!ok || loose)) { print "FAIL G13: deploy_role.tf:" start ": iam:PassRole must list only local.deploy_services roles (no loop over every role, no wildcard)"; bad=1 }
                inst=0 } }
       END { exit bad }' "$dr" || fail=1
fi
bg="$production/break_glass.tf"
if [ -d "$production" ]; then
  grep -Eq 'resource "aws_cloudwatch_event_rule" "migrator_url_read"' "$bg" 2>/dev/null \
    || bad G13 "production must alert on reads of the migrator URL (rule migrator_url_read)"
  grep -Eq '=[[:space:]]*aws_cloudwatch_event_rule\.migrator_url_read\.name' "$bg" 2>/dev/null \
    || bad G13 "production rule migrator_url_read has no alert target"
fi

# --- G14 --- ECR repositories (T-0075): every repository is immutable, scanned on push, KMS-encrypted and under
# the lifecycle policy; the bootstrap-migrate image has its own repository but is never a rolled service (not in
# services, not in local.deploy_services) and deploy.sh pushes it image-only. (Kept here, not in the header list,
# so this stays one hunk next to the open T-0062/T-0067 guardrail PRs.)
for f in $(tf_files); do
  awk -v file="$f" '
    /^[[:space:]]*#/ { next }
    /^resource "aws_ecr_repository" "/ { inb=1; d=0; imm=0; scan=0; kms=0; start=NR }
    inb { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); d+=n-c;
          if ($0 ~ /^[[:space:]]*image_tag_mutability[[:space:]]*=[[:space:]]*"IMMUTABLE"[[:space:]]*$/) imm=1;
          if ($0 ~ /^[[:space:]]*scan_on_push[[:space:]]*=[[:space:]]*true[[:space:]]*$/) scan=1;
          if ($0 ~ /^[[:space:]]*encryption_type[[:space:]]*=[[:space:]]*"KMS"[[:space:]]*$/) kms=1;
          if (d<=0 && (n>0||c>0)) {
            if (!imm)  { print "FAIL G14: " file ":" start ": ECR repository without literal image_tag_mutability = \"IMMUTABLE\""; bad=1 }
            if (!scan) { print "FAIL G14: " file ":" start ": ECR repository without literal scan_on_push = true"; bad=1 }
            if (!kms)  { print "FAIL G14: " file ":" start ": ECR repository without encryption_type = \"KMS\""; bad=1 }
            inb=0 } }
    END { exit bad }' "$f" || fail=1
done
if [ -f "$ecs" ]; then
  grep -Eq '^[[:space:]]*ecr_repos[[:space:]]*=.*"bootstrap-migrate"' "$ecs" \
    || bad G14 "ecs.tf: local.ecr_repos must include \"bootstrap-migrate\" (deploy.sh pushes that image with every release)"
  grep -Eq '^[[:space:]]*for_each[[:space:]]*=[[:space:]]*local\.ecr_repos[[:space:]]*$' "$ecs" \
    || bad G14 "ecs.tf: aws_ecr_repository.this must use for_each = local.ecr_repos"
  awk '/^[[:space:]]*#/ { next } /resource "aws_ecr_lifecycle_policy" "this"/ { inb=1 }
       inb && /for_each[[:space:]]*=/ { ok = ($0 ~ /for_each[[:space:]]*=[[:space:]]*aws_ecr_repository\.this[[:space:]]*$/); exit }
       END { exit ok ? 0 : 1 }' "$ecs" \
    || bad G14 "ecs.tf: aws_ecr_lifecycle_policy.this must cover every repository (for_each = aws_ecr_repository.this)"
  grep -Eq '^[^#]*deploy_services[[:space:]]*=.*bootstrap' "$ecs" \
    && bad G14 "ecs.tf: bootstrap-migrate must never be in local.deploy_services (only the state machine runs it)"
fi
for f in "$staging/main.tf" "$production/main.tf"; do
  [ -f "$f" ] || continue
  grep -Eq '^[^#]*"?bootstrap-migrate"?[[:space:]]*=[[:space:]]*\{' "$f" \
    && bad G14 "$f: bootstrap-migrate must not be an entry of services (it is never an ECS service)"
done
if [ -f "$root/deploy/deploy.sh" ]; then
  grep -Eq '^image_only="bootstrap-migrate"$' "$root/deploy/deploy.sh" \
    || bad G14 "deploy/deploy.sh must push bootstrap-migrate as an image-only release image (image_only=\"bootstrap-migrate\")"
fi
# PR #124 B1: the deploy role can push to the bootstrap-migrate repository, so bootstrap_migrate_image is pinned by
# digest only (no tag alternative) in the module and in every root that declares it.
for f in "$root/modules/platform/variables.tf" "$staging/variables.tf" "$production/variables.tf"; do
  [ -f "$f" ] || continue
  awk '/^[[:space:]]*#/ { next }
       /^variable "bootstrap_migrate_image"/ { inb=1; seen=1 }
       inb && /^[[:space:]]*condition[[:space:]]*=/ {
         dig = index($0, "[a-z0-9._/-]+@sha256:[0-9a-f]{64}$\"") > 0
         tag = ($0 ~ /\|@sha256/) || ($0 ~ /:\[A-Za-z0-9/)
         ok = dig && !tag; exit }
       END { exit (seen && ok) ? 0 : 1 }' "$f" \
    || bad G14 "$f: bootstrap_migrate_image validation must accept only registry/repo@sha256:<64 hex> (no tag pin)"
done

if [ "$fail" -eq 0 ]; then say "guardrails: all checks passed ($root)"; fi
exit "$fail"
