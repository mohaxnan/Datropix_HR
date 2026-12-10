#!/usr/bin/env bash
# Tests for check-guardrails.sh: the real infra/ must pass, and each seeded violation must fail.
# Usage: infra/scripts/test-guardrails.sh   (run from the repo root)
#        GUARDRAIL_SHARD=k/n infra/scripts/test-guardrails.sh   runs only test k, k+n, k+2n, … (T-0081: CI runs the n
#        shards as parallel jobs; together they run every test exactly once). Unset = 1/1 = every test.
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
check="$here/check-guardrails.sh"
infra="$(cd "$here/.." && pwd)"
pass=0; failn=0; units=0; skipn=0

shard="${GUARDRAIL_SHARD:-1/1}"
if ! [[ "$shard" =~ ^([1-9][0-9]*)/([1-9][0-9]*)$ ]] || [ "${BASH_REMATCH[1]}" -gt "${BASH_REMATCH[2]}" ]; then
  echo "GUARDRAIL_SHARD must be k/n with 1 <= k <= n, got: $shard" >&2; exit 2
fi
shard_k="${BASH_REMATCH[1]}"; shard_n="${BASH_REMATCH[2]}"

mine() { # count one test; true when it belongs to this shard (every test does when unsharded). Every test helper
  # (expect, blind, hcl_proof, event patterns) calls it once, BEFORE any check runs, so the split is by test.
  units=$((units+1))
  [ $(( (units - 1) % shard_n + 1 )) -eq "$shard_k" ] && return 0
  skipn=$((skipn+1)); return 1
}

expect() { mine || return 0; run_expect "$@"; }

run_expect() { # run_expect <0|1> <name> <dir>; a seeded test named "G<n> ..." must fail with "FAIL G<n>:" in the output
  local want="$1" name="$2" dir="$3" got gate
  out=$(bash "$check" "$dir" 2>&1); got=$?
  [ "$got" -ne 0 ] && got=1
  gate="${name%% *}"
  if [ "$want" = 1 ] && [ "$got" = 1 ] && [[ "$gate" =~ ^G[0-9]+$ ]] && ! grep -q "FAIL $gate:" <<<"$out"; then
    got="1 (but not from $gate)"
  fi
  if [ "$got" = "$want" ]; then pass=$((pass+1)); echo "ok   $name";
  else failn=$((failn+1)); echo "FAIL $name (want exit $want, got $got)"; echo "$out" | sed 's/^/     /'; fi
}

fresh() { # copy infra (without provider binaries / Terraform data dirs) into a temp dir, print its path
  local d; d="$(mktemp -d)"
  (cd "$infra" && find . -type f \( -name '*.tf' -o -name '*.sh' -o -name '*.md' -o -name '*.example' \
      -o -name '*.hcl' -o -name '*.sql' -o -name '*.yml' -o -name '*.json' -o -name '*.tftpl' \) \
      -not -path '*/.terraform/*' | tar -cf - -T -) | (cd "$d" && tar -xf -)
  echo "$d"
}

expect 0 "real infra passes" "$infra"

d=$(fresh); sed -i 's/synthetic_data_only = true/synthetic_data_only = false/' "$d/envs/staging/main.tf"
expect 1 "G1 staging not synthetic" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals { x = "dxhr-staging/connectors/jisr-api-key" }\n' >> "$d/envs/staging/main.tf"
expect 1 "G2 connector secret in staging" "$d"; rm -rf "$d"

d=$(fresh); printf '\n# seed from db/seeds/pilot-export.sql\n' >> "$d/envs/staging/main.tf"
expect 1 "G3 non-synthetic seed" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals { k = "AKIA%s" }\n' "ABCDEFGHIJKLMNOP" >> "$d/envs/staging/main.tf"
expect 1 "G4 AWS key in file" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals { password = "hunter2hunter2" }\n' >> "$d/envs/staging/main.tf"
expect 1 "G4 literal password" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/storage_encrypted     = true/storage_encrypted     = false/' "$d/modules/platform/database.tf"
expect 1 "G6 unencrypted RDS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "x" {\n  name = "x"\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_s3_bucket" "naked" {\n  bucket = "x"\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G6 bucket without SSE" "$d"; rm -rf "$d"

# T-0047 G6 per block / per directory: each of these passed the old per-file / tree-wide check.
d=$(fresh); printf '\nresource "aws_db_instance" "second" {\n  identifier = "x"\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 second DB instance unencrypted in an encrypted file" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_rds_cluster" "x" {\n  cluster_identifier = "x"\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G6 Aurora cluster unencrypted" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/storage_encrypted     = true/storage_encrypted     = var.db_encrypted/' "$d/modules/platform/database.tf"
expect 1 "G6 storage_encrypted from a variable" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_s3_bucket" "files" {\n  bucket = "x"\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G6 bucket whose SSE config lives in another module" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_s3_bucket" "logs" {\n  bucket = "x"\n}\nresource "aws_s3_bucket_server_side_encryption_configuration" "logs" {\n  bucket = aws_s3_bucket.files.id\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G6 SSE config named like the bucket but pointing elsewhere" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "y" {\n  name = "y"\n  # kms_key_id = aws_kms_key.logs.arn\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group whose kms_key_id is only a comment" "$d"; rm -rf "$d"

# T-0047 G9 exec through a variable / expression, in any directory (not only modules + production).
d=$(fresh); sed -i 's/enable_execute_command = false/enable_execute_command = var.allow_exec/' "$d/modules/platform/ecs.tf"
expect 1 "G9 ECS exec from a variable" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/enable_execute_command = false/enable_execute_command = local.debug ? true : false/' "$d/modules/platform/ecs.tf"
expect 1 "G9 ECS exec from a conditional" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_ecs_service" "dbg" {\n  name                   = "dbg"\n  enable_execute_command = true\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G9 ECS exec on in staging" "$d"; rm -rf "$d"

# T-0047 G10 data-key references outside modules/platform.
d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["kms:Decrypt"]\n    resources = [module.platform.kms_data_key_arn]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 env-level data key Decrypt without ViaService" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["kms:*"]\n    resources = [var.kms_data_key_arn]\n  }\n}\n' >> "$d/monitoring/alerts.tf"
expect 1 "G10 kms:* on the data key variable in monitoring" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    sid       = "BackupServiceDataKey"\n    actions   = ["kms:Decrypt*"]\n    resources = [module.platform.kms_data_key_arn]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 backup exception sid reused outside monitoring/backup.tf" "$d"; rm -rf "$d"

# T-0062 G6: comments in every HCL form, expressions after `true`, null keys (claude-qa P6, claude-security R1-R3).
d=$(fresh); printf '\nresource "aws_db_instance" "c1" {\n  identifier = "x" # storage_encrypted = true\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 storage_encrypted only in a trailing # comment" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_db_instance" "c2" {\n  identifier = "x"\n  // storage_encrypted = true\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 storage_encrypted only in a // comment" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_rds_cluster" "c3" {\n  cluster_identifier = "x"\n  /*\n  storage_encrypted = true\n  */\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 storage_encrypted only inside a /* */ comment" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_db_instance" "c4" {\n  identifier        = "x"\n  storage_encrypted = true ? false : false\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 storage_encrypted = true followed by a conditional" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_db_instance" "c5" {\n  identifier        = "x"\n  storage_encrypted = true && var.x\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 storage_encrypted = true && expression" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "c6" {\n  name       = "x"\n  kms_key_id = null\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group kms_key_id = null" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "c7" {\n  name       = "x"\n  kms_key_id = var.encrypt ? aws_kms_key.logs.arn : null\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group kms_key_id conditional with null" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "c8" {\n  name = "x" # kms_key_id = aws_kms_key.logs.arn\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group kms_key_id only in a trailing comment" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "c9" {\n  name = "x"\n  /* kms_key_id = aws_kms_key.logs.arn */\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group kms_key_id only in a /* */ comment" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_s3_bucket" "c10" {\n  bucket = "x"\n}\nresource "aws_s3_bucket_server_side_encryption_configuration" "c10" {\n  // bucket = aws_s3_bucket.c10.id\n  bucket = aws_s3_bucket.files.id\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G6 SSE config references the bucket only in a // comment" "$d"; rm -rf "$d"

# Neutral: comments next to real values, strings that look like comments, and a ViaService-scoped "*" are fine.
d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "n1" {\n  name       = "a#b//c" # a comment\n  kms_key_id = aws_kms_key.logs.arn // why\n}\nresource "aws_db_instance" "n2" {\n  identifier        = "x" /* note */\n  storage_encrypted = true # literal\n  kms_key_id        = aws_kms_key.data.arn\n}\ndata "aws_iam_policy_document" "n3" {\n  statement {\n    actions   = ["kms:Decrypt"]\n    resources = ["*"]\n    condition {\n      test     = "StringEquals"\n      variable = "kms:ViaService"\n      values   = ["s3.${local.region}.amazonaws.com"]\n    }\n  }\n  statement {\n    actions   = ["kms:Decrypt"]\n    resources = [aws_kms_key.logs.arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 0 "G6/G10 neutral comments, strings, ViaService on * and a non-data key" "$d"; rm -rf "$d"

# T-0062 G10: every decrypt-capable action spelling (claude-qa P1/P2), "*" resource (P3, R4), data key via a
# local (P4, R4), jsonencode/heredoc policies (P5, R4), kms grants (R4), exception path (R5), key policy, condition.
g10_stmt() { # g10_stmt <actions> <resources> [extra lines] -> a policy document appended to envs/staging/main.tf
  printf '\ndata "aws_iam_policy_document" "probe" {\n  statement {\n    actions   = %b\n    resources = %b\n%b  }\n}\n' "$1" "$2" "${3:-}" >> "$d/envs/staging/main.tf"
}
d=$(fresh); g10_stmt '["kms:decrypt"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 lower-case kms:decrypt" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["KMS:Decrypt"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 upper-case KMS:Decrypt" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:De*"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 wildcard kms:De*" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:*crypt"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 wildcard kms:*crypt" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["*"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 bare * action" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '[\n      "s3:GetObject",\n      "kms:Decrypt",\n    ]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 kms:Decrypt on a later line of a multi-line actions list" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:Decrypt"]' '["*"]'
expect 1 "G10 kms:Decrypt on resource * (data key policy delegates to IAM)" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:Decrypt"]' '["arn:aws:kms:me-central-1:000000000000:key/*"]'
expect 1 "G10 kms:Decrypt on a key/* ARN" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals { dk = module.platform.kms_data_key_arn }\n' >> "$d/envs/staging/main.tf"; g10_stmt '["kms:Decrypt"]' '[local.dk]'
expect 1 "G10 data key through a local alias" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:Decrypt"]' '[module.platform.kms_data_key_arn]' '    condition {\n      test     = "StringNotEquals"\n      variable = "kms:ViaService"\n      values   = ["s3.me-central-1.amazonaws.com"]\n    }\n'
expect 1 "G10 kms:ViaService under a negated test" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:Decrypt"]' '[module.platform.kms_data_key_arn]' '    condition {\n      test     = "StringLike"\n      variable = "kms:ViaService"\n      values   = ["*"]\n    }\n'
expect 1 "G10 kms:ViaService = *" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:Decrypt"]' '[module.platform.kms_data_key_arn]' '    # condition { variable = "kms:ViaService" }\n'
expect 1 "G10 kms:ViaService only in a comment" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "probe" {\n  statement {\n    not_actions = ["s3:*"]\n    resources   = [module.platform.kms_data_key_arn]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 not_actions (covers kms:Decrypt)" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_role_policy" "probe" {\n  role = "x"\n  policy = jsonencode({\n    Version   = "2012-10-17"\n    Statement = [{ Effect = "Allow", Action = "kms:Decrypt", Resource = module.platform.kms_data_key_arn }]\n  })\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 jsonencode inline role policy" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_policy" "probe" {\n  name   = "x"\n  policy = <<EOF\n{"Statement":[{"Effect":"Allow","Action":"kms:Decrypt","Resource":"*"}]}\nEOF\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 heredoc IAM policy" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "probe" {\n  source_policy_documents = [jsonencode({ Statement = [] })]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 jsonencode merged into a policy document" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_kms_grant" "probe" {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:aws:iam::000000000000:role/x"\n  operations        = ["Decrypt"]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 kms grant with Decrypt" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      identifiers = \["arn:${local.partition}:iam::${local.account_id}:root"\]|      identifiers = ["arn:${local.partition}:iam::${local.account_id}:root", "arn:${local.partition}:iam::${local.account_id}:role/x"]|' "$d/modules/platform/kms.tf"
expect 1 "G10 data-key policy lets a non-root principal decrypt" "$d"; rm -rf "$d"

d=$(fresh); mkdir -p "$d/modules/x/monitoring"
printf 'data "aws_iam_policy_document" "probe" {\n  statement {\n    sid       = "BackupServiceDataKey"\n    actions   = ["kms:Decrypt"]\n    resources = [var.kms_data_key_arn]\n  }\n}\n' > "$d/modules/x/monitoring/backup.tf"
expect 1 "G10 backup exception sid in another monitoring/backup.tf" "$d"; rm -rf "$d"

# T-0062 round 2 (claude-security #114 B1-B3 + N1, claude-qa N1/N2/N4): brackets inside string values, identifier
# block labels, documents merged into the key policy, not_principals, a foreign account root, an indexed data key,
# a nullable log-group key. Each passed the guard at 20c4528.
ins_after() { # ins_after <file> <sed address regex> <text with \n>: insert text after the matching line
  local t; t="$(mktemp)"; printf '%b\n' "$3" > "$t"; sed -i "/$2/r $t" "$1"; rm -f "$t"
}
dk_hdr='^data "aws_iam_policy_document" "data_key" {$'
dk_stmt() { # dk_stmt <principals block lines> [sid]: a decrypt statement for the data key policy, no ViaService
  printf '  statement {\n    sid       = "%s"\n    actions   = ["kms:Decrypt"]\n    resources = ["*"]\n%s  }\n' "${2:-Probe}" "$1"
}
role_prin='    principals {\n      type        = "AWS"\n      identifiers = ["arn:aws:iam::000000000000:role/x"]\n    }\n'

# B1: a bracket inside a string value must not end / merge a block
d=$(fresh); printf '\nresource "aws_db_instance" "b1" {\n  identifier = "x"\n  tags = {\n    note              = "}"\n    storage_encrypted = true\n  }\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 required attribute only inside a map after a string with a bracket" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "probe" {\n  statement {\n    resources = [module.platform.kms_data_key_arn]\n    condition {\n      test     = "StringEquals"\n      variable = "aws:PrincipalTag/team"\n      values   = ["}"]\n    }\n    actions = ["kms:Decrypt"]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 identity decrypt after a condition value with a bracket" "$d"; rm -rf "$d"

d=$(fresh); ins_after "$d/modules/platform/kms.tf" "$dk_hdr" "$(dk_stmt "$role_prin" 'A{')"'\n  statement {\n    sid       = "B"\n    actions   = ["kms:Encrypt"]\n    resources = ["*"]\n    principals {\n      type        = "AWS"\n      identifiers = ["arn:aws:iam::000000000000:role/x"]\n    }\n    condition {\n      test     = "StringEquals"\n      variable = "kms:ViaService"\n      values   = ["s3.me-central-1.amazonaws.com"]\n    }\n  }\n'
expect 1 "G10 key-policy statement with a bracket in its sid followed by a ViaService statement" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      sid       = "WatchBootstrapExecution"|      sid       = "WatchBootstrapExecution"\n      condition {\n        test     = "StringEquals"\n        variable = "aws:PrincipalTag/team"\n        values   = ["}"]\n      }|; s|      actions   = \["states:DescribeExecution"\]|      actions   = ["states:DescribeExecution", "states:UpdateStateMachine"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role write action after a condition value with a bracket (dynamic content form)" "$d"; rm -rf "$d"

# B2: identifier (unquoted) block labels
d=$(fresh); printf '\nresource aws_kms_grant probe {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:aws:iam::000000000000:role/x"\n  operations        = ["Decrypt"]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 kms grant with Decrypt, identifier labels" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|^resource "aws_kms_key" "data" {$|resource aws_kms_key data {|' "$d/modules/platform/kms.tf"
ins_after "$d/modules/platform/kms.tf" "$dk_hdr" "$(dk_stmt "$role_prin")"
expect 1 "G10 data key declared with identifier labels, non-root decrypt in its policy" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource aws_db_instance b2 {\n  identifier = "x"\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 database with identifier labels, unencrypted" "$d"; rm -rf "$d"

# B3: documents merged into the key policy (two levels: source -> override)
d=$(fresh); ins_after "$d/modules/platform/kms.tf" "$dk_hdr" '  source_policy_documents = [data.aws_iam_policy_document.data_key_l1.json]\n'
printf '\ndata "aws_iam_policy_document" "data_key_l1" {\n  override_policy_documents = [data.aws_iam_policy_document.data_key_l2.json]\n}\ndata "aws_iam_policy_document" "data_key_l2" {\n%b}\n' "$(dk_stmt "$role_prin")" >> "$d/modules/platform/kms.tf"
expect 1 "G10 non-root decrypt in a document merged into the key policy (two levels)" "$d"; rm -rf "$d"

# claude-qa N1 / N2 / N4
d=$(fresh); ins_after "$d/modules/platform/kms.tf" "$dk_hdr" "$(dk_stmt '    not_principals {\n      type        = "AWS"\n      identifiers = ["arn:${local.partition}:iam::${local.account_id}:root"]\n    }\n')"
expect 1 "G10 key policy not_principals root (= everyone else) may decrypt" "$d"; rm -rf "$d"

d=$(fresh); ins_after "$d/modules/platform/kms.tf" "$dk_hdr" "$(dk_stmt '    principals {\n      type        = "AWS"\n      identifiers = ["arn:aws:iam::111122223333:root"]\n    }\n')"
expect 1 "G10 key policy lets another account root decrypt" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "probe" {\n  statement {\n    actions   = ["kms:Decrypt"]\n    resources = [aws_kms_key.data[0].arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G10 indexed data key reference" "$d"; rm -rf "$d"

# claude-security N1: a log-group key that can be null
d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "n1l" {\n  name       = "x"\n  kms_key_id = local.logs_key\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group key from a local" "$d"; rm -rf "$d"

d=$(fresh); sed -i '/  nullable    = false # guardrail G6: a log group key can never be null/d' "$d/modules/network/variables.tf"
expect 1 "G6 log group key from a nullable variable" "$d"; rm -rf "$d"

d=$(fresh); printf '\nvariable "probe_key" {\n  type     = string\n  nullable = false\n  default  = null\n}\nresource "aws_cloudwatch_log_group" "n1v" {\n  name       = "x"\n  kms_key_id = var.probe_key\n}\n' >> "$d/modules/network/main.tf"
expect 1 "G6 log group key from a variable with a default" "$d"; rm -rf "$d"

# Neutral: brackets and escapes in strings, identifier labels on compliant blocks, a non-null key variable.
d=$(fresh); printf '\nresource "aws_db_instance" "n4" {\n  identifier        = "x(1)"\n  storage_encrypted = true\n  tags = {\n    note = "a}b{c]["\n    tpl  = "$${literal}"\n  }\n}\nresource aws_cloudwatch_log_group n5 {\n  name       = "x[1]"\n  kms_key_id = aws_kms_key.logs.arn\n}\ndata aws_iam_policy_document n6 {\n  statement {\n    sid       = "Brackets{}"\n    actions   = ["kms:Decrypt"]\n    resources = ["*"]\n    condition {\n      test     = "StringEquals"\n      variable = "kms:ViaService"\n      values   = ["s3.${local.region}.amazonaws.com"]\n    }\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 0 "G6/G10 neutral: brackets in strings, identifier labels, ViaService statement" "$d"; rm -rf "$d"

# T-0078 (claude-security ruling, spec item 5): kms:ReEncryptFrom = Decrypt in G10 (a)/(b)/(d); plus claude-orch's
# decision on issue 2026-12-10_2359 item 1: kms:CreateGrant without a GrantOperations / GrantIsForAWSResource limit
# = Decrypt. Each seed passed the guard at origin/main 4e99a48 (its matcher only tested "kms:decrypt" / "decrypt").
cond() { # cond <test> <variable> <values>: one condition block (statement indent); ends in a literal \n for %b
  printf '    condition {\n      test     = "%s"\n      variable = "%s"\n      values   = %b\n    }\\n' "$1" "$2" "$3"
}
via_s3='["s3.me-central-1.amazonaws.com"]'
d=$(fresh); g10_stmt '["kms:ReEncryptFrom"]' '["*"]'
expect 1 "G10 identity kms:ReEncryptFrom on * without ViaService" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "probe" {\n  statement {\n    actions   = ["kms:ReEncrypt*"]\n    resources = [aws_kms_key.data.arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G10 kms:ReEncrypt* on aws_kms_key.data.arn" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:reencrypt*"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 lower-case kms:reencrypt*" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:*From"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 wildcard kms:*From" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '[\n      "kms:Encrypt",\n      "kms:Re*",\n    ]' '["*"]'
expect 1 "G10 kms:Re* on a later line of a multi-line actions list" "$d"; rm -rf "$d"

d=$(fresh); ins_after "$d/modules/platform/kms.tf" "$dk_hdr" "$(dk_stmt "$role_prin" | sed 's/kms:Decrypt/kms:ReEncryptFrom/')"
expect 1 "G10 data-key policy gives a non-root principal kms:ReEncryptFrom" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_kms_grant" "probe" {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:aws:iam::000000000000:role/x"\n  operations        = ["ReEncryptFrom"]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 kms grant with ReEncryptFrom" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_kms_grant" "probe" {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:aws:iam::000000000000:role/x"\n  operations = [\n    "Encrypt",\n    "ReEncryptFrom",\n  ]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 kms grant with ReEncryptFrom on a later line" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_kms_grant" "probe" {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:aws:iam::000000000000:role/x"\n  operations = [\n    "Encrypt",\n    var.extra_op,\n  ]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 kms grant with a non-literal operation in a multi-line list" "$d"; rm -rf "$d"

# CreateGrant (orch decision item 1)
d=$(fresh); g10_stmt '["kms:CreateGrant"]' '["*"]'
expect 1 "G10 identity kms:CreateGrant on * without a limit" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:Create*"]' '[module.platform.kms_data_key_arn]'
expect 1 "G10 wildcard kms:Create* on the data key" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:CreateGrant"]' '["*"]' "$(cond ForAllValues:StringEquals kms:GrantOperations '["Encrypt", "Decrypt"]')"
expect 1 "G10 kms:CreateGrant limited to operations that include Decrypt" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:CreateGrant"]' '["*"]' "$(cond ForAnyValue:StringEquals kms:GrantOperations '["Encrypt"]')"
expect 1 "G10 kms:CreateGrant with ForAnyValue (not a limit)" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:CreateGrant"]' '["*"]' "$(cond ForAllValues:StringLike kms:GrantOperations '["*"]')"
expect 1 "G10 kms:CreateGrant with a wildcard GrantOperations limit" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:CreateGrant"]' '["*"]' "$(cond Bool kms:GrantIsForAWSResource '["false"]')"
expect 1 "G10 kms:CreateGrant with GrantIsForAWSResource = false" "$d"; rm -rf "$d"

d=$(fresh); g10_stmt '["kms:CreateGrant", "kms:Decrypt"]' '["*"]' "$(cond Bool kms:GrantIsForAWSResource '["true"]')"
expect 1 "G10 kms:Decrypt next to a CreateGrant limit (limit does not cover Decrypt)" "$d"; rm -rf "$d"

d=$(fresh); ins_after "$d/modules/platform/kms.tf" "$dk_hdr" "$(dk_stmt "$role_prin" | sed 's/kms:Decrypt/kms:CreateGrant/')"
expect 1 "G10 data-key policy gives a non-root principal kms:CreateGrant" "$d"; rm -rf "$d"

# Neutral (must PASS): ReEncryptTo only, ReEncryptFrom with ViaService (multi-line values), Encrypt/ReEncryptTo
# grant, CreateGrant limited by GrantIsForAWSResource or by a multi-line non-decrypt GrantOperations list.
d=$(fresh); printf '\ndata "aws_iam_policy_document" "t78n1" {\n  statement {\n    actions   = ["kms:ReEncryptTo"]\n    resources = ["*"]\n  }\n  statement {\n    actions   = ["kms:ReEncryptFrom"]\n    resources = ["*"]\n%b  }\n  statement {\n    actions   = ["kms:CreateGrant"]\n    resources = ["*"]\n%b  }\n  statement {\n    actions   = ["kms:CreateGrant"]\n    resources = ["*"]\n%b  }\n}\nresource "aws_kms_grant" "t78n2" {\n  key_id            = aws_kms_key.data.arn\n  grantee_principal = "arn:${local.partition}:iam::000000000000:role/x"\n  operations        = ["Encrypt", "ReEncryptTo"]\n}\n' \
  "$(cond StringEquals kms:ViaService '[\n        "s3.me-central-1.amazonaws.com",\n        "rds.me-central-1.amazonaws.com",\n      ]')" \
  "$(cond Bool kms:GrantIsForAWSResource '["true"]')" \
  "$(cond ForAllValues:StringEquals kms:GrantOperations '[\n        "Encrypt",\n        "GenerateDataKey",\n      ]')" >> "$d/modules/platform/ecs.tf"
expect 0 "G10 neutral (T-0078): ReEncryptTo, ReEncryptFrom + ViaService, CreateGrant limits, Encrypt/ReEncryptTo grant" "$d"; rm -rf "$d"

# T-0077 items 1 + 4 (G15): deploy-role permissions only in deploy_role.tf, no managed policy on it; AWS managed
# policies only from the allow-list, as literal ARNs. Each seed passed the guard at T-0078's head (no G15 then).
d=$(fresh); printf '\nresource "aws_iam_role_policy" "probe" {\n  role   = aws_iam_role.deploy.id\n  policy = data.aws_iam_policy_document.deploy.json\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 deploy role inline policy outside deploy_role.tf" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals {\n  deploy_name = aws_iam_role.deploy.name\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 deploy role aliased by a local outside deploy_role.tf" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_role_policy_attachment" "probe" {\n  role       = aws_iam_role.deploy.name\n  policy_arn = "arn:${local.partition}:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy"\n}\n' >> "$d/modules/platform/deploy_role.tf"
expect 1 "G15 managed policy attached to the deploy role inside deploy_role.tf (even allow-listed)" "$d"; rm -rf "$d"

d=$(fresh); ins_after "$d/modules/platform/deploy_role.tf" 'github-deploy"$' '  managed_policy_arns  = []'
expect 1 "G15 deploy role with managed_policy_arns" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals {\n  dr = module.platform.deploy_role_arn\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 deploy_role_arn output used by a local" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_role_policy" "probe" {\n  role   = "dxhr-staging-github-deploy"\n  policy = data.aws_iam_policy_document.probe.json\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 deploy role named by a string outside deploy_role.tf" "$d"; rm -rf "$d"

g15_att() { # g15_att <policy_arn value>: a managed-policy attachment appended to modules/platform/ecs.tf
  printf '\nresource "aws_iam_role_policy_attachment" "probe" {\n  role       = aws_iam_role.probe.name\n  policy_arn = %s\n}\n' "$1" >> "$d/modules/platform/ecs.tf"
}
# PR #132 B1 (positive form): an IAM attachment names its role only as a literal aws_iam_role.<x>[…].name|id. Each
# seed below passed the guard at #132 head 75c7a28 (computed deploy-role name not recognised there).
g15_role() { # g15_role <resource type> <attribute> <value>: appended to modules/platform/ecs.tf
  printf '\nresource "%s" "probe" {\n  %s = %s\n  policy = data.aws_iam_policy_document.probe.json\n}\n' "$1" "$2" "$3" >> "$d/modules/platform/ecs.tf"
}
d=$(fresh); g15_role aws_iam_role_policy role 'join("-", [var.name, "github", "deploy"])'
expect 1 "G15 role name built by a function call" "$d"; rm -rf "$d"

d=$(fresh); g15_role aws_iam_role_policy_attachment role '"${var.name}-github-${"deploy"}"'
expect 1 "G15 role name by split interpolation" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_role" "d" {\n  name = format("%%s-github-%%s", "dxhr-staging", "deploy")\n}\nresource "aws_iam_role_policy" "probe2" {\n  role   = data.aws_iam_role.d.name\n  policy = data.aws_iam_policy_document.probe.json\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 role from a data aws_iam_role lookup" "$d"; rm -rf "$d"

d=$(fresh); g15_role aws_iam_role_policy role 'var.role_name'
expect 1 "G15 role name from a variable" "$d"; rm -rf "$d"

d=$(fresh); g15_role aws_iam_role_policies_exclusive role_name 'local.rn'
expect 1 "G15 role_name from a local" "$d"; rm -rf "$d"

d=$(fresh); g15_role aws_iam_role_policy role '"${aws_iam_role.task["api"].name}"'
expect 1 "G15 role reference wrapped in an interpolated string" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_policy_attachment" "probe" {\n  name       = "x"\n  policy_arn = aws_iam_policy.probe.arn\n  roles = [\n    aws_iam_role.task["api"].name,\n    lower(var.name),\n  ]\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 computed entry on a later line of a roles list" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_instance_profile" "probe" {\n  name = "x"\n  role = trimspace(local.deploy_name)\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 instance profile role computed" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_role_policy" "probe" {\n  role   = aws_iam_role.task["api"].name_prefix\n  policy = data.aws_iam_policy_document.probe.json\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 role attribute other than .name/.id" "$d"; rm -rf "$d"

# Neutral (must PASS): indexed and plain references, a multi-line roles list of references.
d=$(fresh); printf '\nresource "aws_iam_role_policy" "t77r1" {\n  role   = aws_iam_role.task["api"].id\n  policy = data.aws_iam_policy_document.t77r1.json\n}\nresource "aws_iam_policy_attachment" "t77r2" {\n  name       = "x"\n  policy_arn = aws_iam_policy.t77r2.arn\n  roles = [\n    aws_iam_role.execution["api"].name,\n    aws_iam_role.task[each.key].name,\n  ]\n}\nresource "aws_iam_instance_profile" "t77r3" {\n  name = "x"\n  role = aws_iam_role.flow.name\n}\n' >> "$d/modules/platform/ecs.tf"
expect 0 "G15 neutral (B1): literal aws_iam_role.<x>[…].name|id references" "$d"; rm -rf "$d"

# PR #132 B2 (claude-security delta @ df0bbaf): another aws_iam_role must not be able to BE the deploy role.
# Each seed below passed the guard at #132 head df0bbaf (no rule read import / moved / removed blocks, the
# existence of aws_iam_role.deploy in deploy_role.tf or who carries the GitHub OIDC trust).
d=$(fresh); printf '\nlocals { n = join("-", [var.name_prefix, "github", "deploy"]) }\nimport {\n  to = aws_iam_role.x\n  id = local.n\n}\nresource "aws_iam_role" "x" {\n  name               = local.n\n  assume_role_policy = data.aws_iam_policy_document.probe.json\n}\nresource "aws_iam_role_policy" "p" {\n  role   = aws_iam_role.x.name\n  policy = data.aws_iam_policy_document.probe.json\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G0 import block adopts the deploy role into another aws_iam_role" "$d"; rm -rf "$d"

d=$(fresh); printf '\nmoved {\n  from = aws_iam_role.deploy\n  to   = aws_iam_role.x\n}\n' >> "$d/modules/platform/deploy_role.tf"
expect 1 "G0 moved block inside deploy_role.tf renames the deploy role away" "$d"; rm -rf "$d"

d=$(fresh); printf '\nremoved {\n  from = aws_iam_role.flow\n  lifecycle {\n    destroy = false\n  }\n}\n' >> "$d/modules/network/main.tf"
expect 1 "G0 removed block" "$d"; rm -rf "$d"

d=$(fresh); sed -n '/^resource "aws_iam_role" "deploy" {/,/^}/p' "$d/modules/platform/deploy_role.tf" | sed 's/-github-deploy/-gh-dep/' >> "$d/modules/platform/ecs.tf"
sed -i '/^resource "aws_iam_role" "deploy" {/,/^}/d' "$d/modules/platform/deploy_role.tf"
expect 1 "G15 aws_iam_role.deploy declared outside deploy_role.tf" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/^resource "aws_iam_role" "deploy" {/resource "aws_iam_role" "deploy2" {/' "$d/modules/platform/deploy_role.tf"
expect 1 "G15 deploy_role.tf without resource aws_iam_role deploy" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_role" "x" {\n  name               = "x"\n  assume_role_policy = data.aws_iam_policy_document.ecs_tasks_assume.json\n}\n' >> "$d/modules/platform/deploy_role.tf"
expect 1 "G15 second aws_iam_role in deploy_role.tf" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_role" "x" {\n  name               = "x"\n  assume_role_policy = data.aws_iam_policy_document.deploy_assume.json\n}\nresource "aws_iam_role_policy" "p" {\n  role   = aws_iam_role.x.name\n  policy = data.aws_iam_policy_document.probe.json\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 another role reuses the GitHub OIDC trust document" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "t" {\n  source_policy_documents = [data.aws_iam_policy_document.deploy_assume.json]\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 GitHub OIDC trust document merged into another document" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "t" {\n  statement {\n    actions = ["sts:AssumeRoleWith*"]\n    principals {\n      type        = "Federated"\n      identifiers = [local.p]\n    }\n  }\n}\nresource "aws_iam_role" "x" {\n  name               = "x"\n  assume_role_policy = data.aws_iam_policy_document.t.json\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 Federated (OIDC) trust on a role outside deploy_role.tf" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "t" {\n  statement {\n    actions = ["sts:AssumeRole"]\n    principals {\n      type        = var.ptype\n      identifiers = [local.p]\n    }\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 principals type from a variable" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "t" {\n  statement {\n    actions = ["sts:*"]\n    principals {\n      type        = "AWS"\n      identifiers = ["*"]\n    }\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 trust action wildcard covering AssumeRoleWithWebIdentity" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "t" {\n  statement {\n    actions = ["sts:AssumeRoleWith${"Web"}Identity"]\n    principals {\n      type        = "Service"\n      identifiers = ["ecs-tasks.amazonaws.com"]\n    }\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 trust action built by interpolation" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_openid_connect_provider" "gh" {\n  url = "https://token.actions.githubusercontent.com"\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G15 GitHub OIDC provider named outside deploy_role.tf" "$d"; rm -rf "$d"

# PR #132 N3: a one-line resource block hid its only argument from the line-based rules (passed at df0bbaf).
d=$(fresh); printf '\nresource "aws_iam_instance_profile" "probe" { role = local.deploy_name }\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G0 one-line resource block (instance profile role)" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_role" "d" { name = "x" }\n' >> "$d/envs/staging/main.tf"
expect 1 "G0 one-line data block" "$d"; rm -rf "$d"

# Neutral (must PASS): empty one-line data blocks, a Service trust with plain actions on a new role.
d=$(fresh); printf '\ndata "aws_region" "t77n" {}\ndata "aws_partition" "t77n" { }\ndata "aws_iam_policy_document" "t77n" {\n  statement {\n    actions = ["sts:AssumeRole", "sts:TagSession"]\n    principals {\n      type        = "Service"\n      identifiers = ["ecs-tasks.amazonaws.com"]\n    }\n  }\n}\nresource "aws_iam_role" "t77n" {\n  name               = "t77n"\n  assume_role_policy = data.aws_iam_policy_document.t77n.json\n}\n' >> "$d/modules/platform/ecs.tf"
expect 0 "G15 neutral (B2/N3): empty one-line data blocks, Service trust role outside deploy_role.tf" "$d"; rm -rf "$d"

d=$(fresh); g15_att '"arn:aws:iam::aws:policy/AdministratorAccess"'
expect 1 "G15 AWS managed policy not on the allow-list" "$d"; rm -rf "$d"

d=$(fresh); g15_att 'data.aws_iam_policy.admin.arn'
expect 1 "G15 managed policy from a data aws_iam_policy lookup" "$d"; rm -rf "$d"

d=$(fresh); g15_att '"arn:${local.partition}:iam::aws:policy/${var.extra_policy}"'
expect 1 "G15 AWS managed policy name interpolated" "$d"; rm -rf "$d"

d=$(fresh); g15_att 'var.extra_policy_arn'
expect 1 "G15 managed policy ARN from a variable" "$d"; rm -rf "$d"

d=$(fresh); g15_att '"arn:aws:iam::000000000000:policy/probe"'
expect 1 "G15 customer-managed policy by ARN string" "$d"; rm -rf "$d"

d=$(fresh); g15_att 'local.extra[each.value]'
expect 1 "G15 lookup in a local not named *_managed_policy_arns" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_iam_role" "probe" {\n  name               = "x"\n  assume_role_policy = data.aws_iam_policy_document.probe.json\n  managed_policy_arns = [\n    "arn:${local.partition}:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy",\n    "arn:${local.partition}:iam::aws:policy/PowerUserAccess",\n  ]\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G15 not allow-listed ARN on a later line of managed_policy_arns" "$d"; rm -rf "$d"

d=$(fresh); ins_after "$d/monitoring/backup.tf" 'backup_managed_policy_arns = {$' '    Probe = "arn:${local.partition}:iam::aws:policy/AdministratorAccess"'
expect 1 "G15 backup managed-policy map gains a policy not on the allow-list" "$d"; rm -rf "$d"

d=$(fresh); ins_after "$d/monitoring/backup.tf" 'backup_managed_policy_arns = {$' '    Probe = var.extra_policy_arn'
expect 1 "G15 backup managed-policy map entry from a variable" "$d"; rm -rf "$d"

# Neutral (must PASS): customer-managed aws_iam_policy.<x>.arn, allow-listed literal with the data.aws_partition
# form (T-0082: a literal `aws` partition is now G16), an allow-listed multi-line managed_policy_arns, a
# re-exported deploy_role_arn output.
d=$(fresh); printf '\nresource "aws_iam_role_policy_attachment" "t77n1" {\n  role       = aws_iam_role.flow.name\n  policy_arn = aws_iam_policy.t77n1.arn\n}\nresource "aws_iam_role_policy_attachment" "t77n2" {\n  role       = aws_iam_role.flow.name\n  policy_arn = "arn:${data.aws_partition.current.partition}:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy"\n}\nresource "aws_iam_role" "t77n3" {\n  name               = "x"\n  assume_role_policy = data.aws_iam_policy_document.t77n3.json\n  managed_policy_arns = [\n    "arn:${local.partition}:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy",\n  ]\n}\n' >> "$d/modules/platform/ecs.tf"
printf '\noutput "t77n4" {\n  value = module.platform.deploy_role_arn\n}\n' >> "$d/envs/staging/outputs.tf"
expect 0 "G15 neutral: aws_iam_policy ARN, allow-listed literals, deploy_role_arn re-export" "$d"; rm -rf "$d"

# T-0077 items 6 + 7 (G0): terraform test files may not load modules; root path checked under LC_ALL=C.
d=$(fresh); printf '\nrun "probe" {\n  command = plan\n  module {\n    source = "../../../modules/platform"\n  }\n}\n' >> "$d/envs/production/tests/production.tftest.hcl"
expect 1 "G0 module block in a terraform test file" "$d"; rm -rf "$d"

d=$(fresh); printf '{"run": {"probe": {"command": "plan"}}}\n' > "$d/envs/production/tests/probe.tftest.json"
expect 1 "G0 terraform test file in JSON form" "$d"; rm -rf "$d"

d=$(fresh); d2="$d-a:b"; mv "$d" "$d2"
expect 1 "G0 infra dir path with a colon (Windows drive form)" "$d2"; rm -rf "$d2"

d=$(fresh); d2="$d"$'-a\nb'; mv "$d" "$d2"
expect 1 "G0 infra dir path with a newline" "$d2"; rm -rf "$d2"

# T-0062 round 3 (claude-security #114 R1/R2, claude-qa N7): fail closed (G0) on text the rules cannot read.
# R1: block headers canon() cannot parse (escape in a quoted label, non-ASCII identifier label)
d=$(fresh); printf '\nresource "aws_kms\\u005fgrant" "probe" {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:aws:iam::000000000000:role/x"\n  operations        = ["Decrypt"]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G0 kms grant with an escaped type label" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|^resource "aws_kms_key" "data" {$|resource "aws_kms_key" "d\\u0061ta" {|' "$d/modules/platform/kms.tf"
ins_after "$d/modules/platform/kms.tf" "$dk_hdr" "$(dk_stmt "$role_prin")"
expect 1 "G0 data key with an escaped name label, non-root decrypt in its policy" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource aws_kms_grant prob\303\251 {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:aws:iam::000000000000:role/x"\n  operations        = ["Decrypt"]\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G0 kms grant with a non-ASCII identifier label" "$d"; rm -rf "$d"

# R2: Terraform file forms the rules never read (JSON syntax, override files merged into other files' blocks)
d=$(fresh); printf '{"resource": {"aws_kms_grant": {"probe": {"key_id": "x", "grantee_principal": "x", "operations": ["Decrypt"]}}}}\n' > "$d/envs/staging/probe.tf.json"
expect 1 "G0 kms grant in a .tf.json file" "$d"; rm -rf "$d"

d=$(fresh); printf 'resource "aws_ecs_task_definition" "bootstrap_migrate" {\n  task_role_arn = "x"\n}\n' > "$d/modules/platform/bootstrap_override.tf"
expect 1 "G0 bootstrap task role added by a *_override.tf file" "$d"; rm -rf "$d"

d=$(fresh); printf 'data "aws_iam_policy_document" "deploy" {\n  statement {\n    actions   = ["ecs:RunTask"]\n    resources = ["*"]\n  }\n}\n' > "$d/modules/platform/override.tf"
expect 1 "G0 deploy policy replaced by an override.tf file" "$d"; rm -rf "$d"

d=$(fresh); printf 'resource "aws_db_instance" "tofu" {\n  identifier = "x"\n}\n' > "$d/modules/platform/probe.tofu"
expect 1 "G0 OpenTofu-only .tofu file" "$d"; rm -rf "$d"

# Neutral: header spellings canon() turns into the canonical form, and lines that start with a block keyword
# but are not headers (attributes, list items).
d=$(fresh); printf '\nresource"aws_db_instance""n8"{\n  identifier        = "x"\n  storage_encrypted = true\n}\ndata   aws_iam_policy_document   n9 {\n  source_policy_documents = [\n    data.aws_iam_policy_document.n10.json,\n  ]\n}\ndata "aws_iam_policy_document" "n10" {\n  dynamic   statement {\n    for_each = []\n    content {\n      actions   = ["s3:GetObject"]\n      resources = ["*"]\n      condition {\n        test     = "StringEquals"\n        variable = "aws:PrincipalTag/team"\n        values   = ["x"]\n      }\n    }\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 0 "G0 neutral: unspaced / identifier headers, keyword-led attributes and list items" "$d"; rm -rf "$d"

# T-0062 round 4 (claude-security R3 = claude-qa Q1, security N-BOM): paths the `for f in $(tf_files)` loops split
# or glob-expand, and a leading BOM. Each seed is the G10 (d) Decrypt grant (control: "G10 kms grant with Decrypt"
# above fails G10). blind() requires FAIL G0 AND no FAIL from any other gate: that is the proof the pre-fix guard
# (no G0 (c)/(d)) passed the seed, because no other rule saw the grant.
grant='resource "aws_kms_grant" "probe" {\n  key_id            = module.platform.kms_data_key_arn\n  grantee_principal = "arn:${local.partition}:iam::000000000000:role/x"\n  operations        = ["Decrypt"]\n}\n'
blind() { # blind <name> <dir>
  mine || return 0
  run_expect 1 "$1" "$2"
  if grep -qE '^FAIL G([1-9]|1[0-9]):' <<<"$out"; then failn=$((failn+1)); echo "FAIL $1: another gate saw the seed, so it does not prove the pre-fix miss"; echo "$out" | sed 's/^/     /'
  else pass=$((pass+1)); echo "ok   $1: no rule but G0 saw it (pre-fix guard passed it)"; fi
}
d=$(fresh); printf "$grant" > "$d/envs/staging/a b.tf"
blind "G0 kms grant in a file whose name has a space" "$d"; rm -rf "$d"

d=$(fresh); mkdir -p "$d/envs/staging/x y"; printf "$grant" > "$d/envs/staging/x y/main.tf"
printf '\nmodule "probe" {\n  source = "./x y"\n}\n' >> "$d/envs/staging/main.tf"
blind "G0 kms grant in a module directory whose name has a space" "$d"; rm -rf "$d"

# glob character: `mai[n].tf` expands to the existing main.tf, so the seeded file itself is never read
d=$(fresh); printf "$grant" > "$d/envs/staging/mai[n].tf"
blind "G0 kms grant in a file whose name has a glob character" "$d"; rm -rf "$d"

d=$(fresh); printf '\xef\xbb\xbf'"$grant" > "$d/envs/staging/probe.tf"
blind "G0 kms grant behind a UTF-8 BOM" "$d"; rm -rf "$d"

d=$(fresh); mv "$d" "$d a"; expect 1 "G0 infra dir path has a space" "$d a"; rm -rf "$d a"

# Neutral: names with every allowed punctuation (. _ -) in file and directory, compliant content.
d=$(fresh); mkdir -p "$d/modules/platform/sub-dir_v2.x"
printf 'resource "aws_db_instance" "n11" {\n  identifier        = "x"\n  storage_encrypted = true\n}\n' > "$d/modules/platform/probe-1_v2.x.tf"
printf 'variable "n12" {\n  type = string\n}\n' > "$d/modules/platform/sub-dir_v2.x/main.tf"
expect 0 "G0 neutral: . _ - in file and directory names" "$d"; rm -rf "$d"

# T-0062 round 5 (claude-security R4, claude-qa N9): a module source that loads code from outside the files the
# rules read. Each form is seeded with blind() (FAIL G0, no other gate): the pre-fix guard passed it. Where the
# form can hold local code, that code is the same Decrypt grant as above.
modcall() { # modcall <source> [file]: append a module call to envs/staging/main.tf (or the given file)
  printf '\nmodule "probe" {\n  source = "%s"\n}\n' "$1" >> "${2:-$d/envs/staging/main.tf}"
}
d=$(fresh); mkdir -p "$d/envs/staging/.terraform/m"; printf "$grant" > "$d/envs/staging/.terraform/m/main.tf"
modcall "./.terraform/m"
blind "G0 kms grant in a module under a force-added .terraform directory" "$d"; rm -rf "$d"

d=$(fresh); o="$d-outside"; mkdir -p "$o"; printf "$grant" > "$o/main.tf"
modcall "../../../$(basename "$o")"   # envs/staging -> ../../ = the infra dir, one more = its parent
blind "G0 kms grant in a module outside the infra dir (escaping ../ path)" "$d"; rm -rf "$d" "$o"

d=$(fresh); o="$d-abs"; mkdir -p "$o"; printf "$grant" > "$o/main.tf"
modcall "$o"
blind "G0 kms grant in a module at an absolute path" "$d"; rm -rf "$d" "$o"

d=$(fresh); printf '\nmodule "probe" {\n  source  = "terraform-aws-modules/kms/aws"\n  version = "3.1.0"\n}\n' >> "$d/envs/staging/main.tf"
blind "G0 registry module source" "$d"; rm -rf "$d"

d=$(fresh); modcall "git::https://example.com/probe.git?ref=v1"
blind "G0 git module source" "$d"; rm -rf "$d"

d=$(fresh); modcall "https://example.com/probe.zip"
blind "G0 http(s) module source" "$d"; rm -rf "$d"

d=$(fresh); modcall "s3::https://s3.amazonaws.com/probe/m.zip"
blind "G0 s3 module source" "$d"; rm -rf "$d"

# symlinked directory: the source path itself is a clean ./ path inside infra/, only the link escapes
d=$(fresh); o="$d-linked"; mkdir -p "$o"; printf "$grant" > "$o/main.tf"; ln -s "$o" "$d/envs/staging/linked"
modcall "./linked"
blind "G0 kms grant in a module reached through a symlinked directory" "$d"; rm -rf "$d" "$o"

d=$(fresh); o="$d-linkf"; mkdir -p "$o"; printf 'variable "n" {\n  type = string\n}\n' > "$o/v.tf"; ln -s "$o/v.tf" "$d/envs/staging/v.tf"
expect 1 "G0 symlinked file under infra" "$d"; rm -rf "$d" "$o"

d=$(fresh); printf '\nmodule "probe" { source = "../../modules/network" }\n' >> "$d/envs/staging/main.tf"
expect 1 "G0 one-line module block" "$d"; rm -rf "$d"

d=$(fresh); printf '\nmodule "probe" {\n  version = "1.0.0"\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G0 module block without a source" "$d"; rm -rf "$d"

d=$(fresh); modcall "../../modules/does-not-exist"
expect 1 "G0 module source to a directory that does not exist" "$d"; rm -rf "$d"

# Neutral: ./ and ../ sources (with . and .. components) to directories inside infra/, a module argument map.
d=$(fresh); mkdir -p "$d/envs/staging/sub" "$d/modules/probe-mod_v2"
printf 'variable "n13" {\n  type    = string\n  default = "x"\n}\n' > "$d/envs/staging/sub/main.tf"
cp "$d/envs/staging/sub/main.tf" "$d/modules/probe-mod_v2/main.tf"
printf '\nmodule "n13a" {\n  source = "./sub"\n}\nmodule "n13b" {\n  source = "../../modules/./platform/../probe-mod_v2"\n  n13    = "y"\n  providers = {\n    aws = aws\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 0 "G0 neutral: ./ and ../ module sources inside the infra dir" "$d"; rm -rf "$d"

# G5 (security round 4, non-blocking): an auto-loaded *.tfvars.json tracked by git. Needs git (CI iac has it).
if command -v git >/dev/null 2>&1; then
  d=$(fresh); printf '{"aws_region": "us-east-1"}\n' > "$d/envs/staging/terraform.tfvars.json"
  git -C "$d" init -q && git -C "$d" add -f envs/staging/terraform.tfvars.json
  here_pwd="$PWD"; cd "$d" || exit 1
  expect 1 "G5 tracked terraform.tfvars.json" "$d"
  cd "$here_pwd" || exit 1; rm -rf "$d"
else
  echo "skip G5 tracked terraform.tfvars.json (git not installed here)"
fi

# R1/R2 proof that the G0 forms are real Terraform (review: "confirm with terraform validate"): same label and
# file shapes on the built-in terraform_data resource (no provider download, no credentials). Runs where
# terraform is installed (CI job iac); skipped elsewhere.
hcl_proof() { # hcl_proof <name> <0|1 expected validate exit> <grep ERE that must be in the output, or ""> <dir>
  local out got
  mine || return 0
  out=$(terraform -chdir="$4" init -backend=false -no-color >/dev/null 2>&1 && terraform -chdir="$4" validate -no-color 2>&1); got=$?
  [ "$got" -ne 0 ] && got=1
  if [ "$got" = "$2" ] && { [ -z "$3" ] || grep -Eq "$3" <<<"$out"; }; then pass=$((pass+1)); echo "ok   terraform: $1"
  else failn=$((failn+1)); echo "FAIL terraform: $1 (want validate exit $2, got $got)"; echo "$out" | sed 's/^/     /'; fi
}
if command -v terraform >/dev/null 2>&1; then
  # R1: escaped labels are decoded (the references below only resolve if they are), non-ASCII identifiers and
  # unspaced headers are accepted.
  d=$(mktemp -d); printf 'resource "terraform_d\\u0061ta" "esc_type" {}\nresource "terraform_data" "pro\\u0062e" {}\nresource terraform_data prob\303\251 {}\nresource"terraform_data""tight"{}\noutput "o" {\n  value = [terraform_data.esc_type.id, terraform_data.probe.id, terraform_data.prob\303\251.id, terraform_data.tight.id]\n}\n' > "$d/main.tf"
  hcl_proof "escaped / non-ASCII / unspaced block labels are valid and decoded" 0 "" "$d"; rm -rf "$d"
  # R2: a .tf.json file and override files are loaded (their undeclared reference breaks validate).
  for form in extra.tf.json x_override.tf override.tf; do
    d=$(mktemp -d); printf 'resource "terraform_data" "x" {\n  input = "a"\n}\n' > "$d/main.tf"
    case "$form" in
      *.json) printf '{"output": {"j": {"value": "${var.r2_probe}"}}}\n' > "$d/$form" ;;
      *) printf 'resource "terraform_data" "x" {\n  input = var.r2_probe\n}\n' > "$d/$form" ;;
    esac
    hcl_proof "$form is loaded by Terraform" 1 'r2_probe' "$d"; rm -rf "$d"
  done
else
  echo "SKIP terraform proofs of the G0 forms: terraform not installed here (CI job iac runs them)"
fi

# T-0049 G11 bootstrap-migrate task.
d=$(fresh); sed -i 's|{ name = "DB_MASTER_PASSWORD", valueFrom = .*|{ name = "DB_MASTER_PASSWORD", value = "x" },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap master password as plain env" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "APP_USER_PASSWORD", valueFrom = .*|{ name = "APP_USER_PASSWORD", value = var.app_user_password },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap role password from a variable" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "DATABASE_MIGRATOR_URL", valueFrom = .*||' "$d/modules/platform/bootstrap.tf"
sed -i 's|{ name = "APP_ENV", value = var.environment },|{ name = "APP_ENV", value = var.environment },\n      { name = "DATABASE_MIGRATOR_URL", value = local.url },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap migrator URL moved to environment" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|  # no task_role_arn on purpose.*|  task_role_arn = aws_iam_role.execution.arn|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task gets a task role" "$d"; rm -rf "$d"

# PR #60 review B1: the deploy role must not run the task itself, only start the pinned state machine.
d=$(fresh); sed -i 's|      actions   = \["states:StartExecution"\]|      actions   = ["states:StartExecution", "ecs:RunTask"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role regains ecs:RunTask" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      resources = \[aws_sfn_state_machine.bootstrap_migrate\[0\].arn\]|      resources = [aws_sfn_state_machine.bootstrap_migrate[0].arn, aws_iam_role.bootstrap_execution[0].arn]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role references the bootstrap execution role" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      resources = \[aws_sfn_state_machine.bootstrap_migrate\[0\].arn\]|      resources = ["*"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role may start any state machine" "$d"; rm -rf "$d"

# PR #107 G11-A: the deploy role only starts + reads the state machine; its states: actions are allow-listed.
d=$(fresh); sed -i 's|      actions   = \["states:DescribeStateMachine"\]|      actions   = ["states:DescribeStateMachine", "states:UpdateStateMachine"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role gets a write action on the bootstrap state machine" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      actions   = \["states:StartExecution"\]|      actions   = ["states:*"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role gets states:* on the bootstrap state machine" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      actions   = \["states:DescribeStateMachine"\]|      actions   = ["states:Describe*"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role gets a states: action wildcard" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|    resources = \[aws_ecs_task_definition.bootstrap_migrate\[0\].arn\]|    resources = ["arn:${local.partition}:ecs:${local.region}:${local.account_id}:task-definition/${local.bootstrap_family}:*"]|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine role may RunTask any revision of the family" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|          TaskDefinition = aws_ecs_task_definition.bootstrap_migrate\[0\].arn|          TaskDefinition = aws_ecs_task_definition.bootstrap_migrate[0].family|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine runs the family, not the pinned revision" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|          LaunchType     = "FARGATE"|          LaunchType     = "FARGATE"\n          Overrides      = { ContainerOverrides = [] }|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine passes Overrides" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|          LaunchType     = "FARGATE"|          "Overrides.$"  = "$.overrides"|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine reads overrides from the execution input" "$d"; rm -rf "$d"

# T-0067: the deploy role's states:* allow-list (StartExecution on the bootstrap machine + literal Describe*).
dr_start='      actions   = \["states:StartExecution"\]'
dr_watch='      actions   = \["states:DescribeExecution"\]'
d=$(fresh); sed -i "s|$dr_start|      actions   = [\"states:StartExecution\", \"states:UpdateStateMachine\"]|" "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role may UpdateStateMachine" "$d"; rm -rf "$d"

d=$(fresh); sed -i "s|$dr_watch|      actions   = [\"states:*\"]|" "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role states:* on its executions" "$d"; rm -rf "$d"

d=$(fresh); sed -i "s|$dr_start|      actions   = [\"states:Start*\"]|" "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role states:Start* (incl. StartSyncExecution)" "$d"; rm -rf "$d"

d=$(fresh); sed -i "s|$dr_watch|      actions   = [\"states:Describe*\"]|" "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role states:Describe* wildcard" "$d"; rm -rf "$d"

d=$(fresh); sed -i "s|$dr_watch|      actions   = [\"states:DescribeExecution\", \"STATES:StopExecution\"]|" "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role upper-case STATES:StopExecution" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|    actions   = \["cloudfront:CreateInvalidation"\]|    actions   = ["cloudfront:CreateInvalidation", "st*:*"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role service wildcard st*:* reaches states" "$d"; rm -rf "$d"

d=$(fresh); sed -i "s|$dr_watch|      not_actions = [\"s3:*\"]|" "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role not_actions" "$d"; rm -rf "$d"

d=$(fresh); sed -i "s|$dr_watch|      actions   = [\"states:DescribeExecution\", \"states:DescribeStateMachine\"]|" "$d/modules/platform/deploy_role.tf"
expect 0 "G11 neutral: literal states:Describe* actions are allowed" "$d"; rm -rf "$d"

# claude-security #115 (B1 in the T-0067 rule): a bracket in a string value before the actions line, in the
# dynamic "statement" / content {} form. Upper-case STATES: so only the T-0067 rule (case-insensitive) can see it.
d=$(fresh); sed -i "s|      sid       = \"WatchBootstrapExecution\"|      sid       = \"WatchBootstrapExecution\"\n      condition {\n        test     = \"StringEquals\"\n        variable = \"aws:PrincipalTag/team\"\n        values   = [\"}\"]\n      }|; s|$dr_watch|      actions   = [\"states:DescribeExecution\", \"STATES:UpdateStateMachine\"]|" "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role write action after a bracket in a condition value (T-0067 rule, content form)" "$d"; rm -rf "$d"

# Review S2: image contract pinned in the task definition.
d=$(fresh); sed -i '/entryPoint             = \[var.bootstrap_migrate_entrypoint\]/d' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task without entryPoint" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "APP_ENV", value = var.environment },|{ name = "APP_ENV", value = var.environment },\n      { name = "PGSSLMODE", value = "prefer" },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task sets a libpq TLS variable" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "APP_ENV", value = var.environment },|{ name = "APP_ENV", value = var.environment },\n      { name = "RUST_LOG", value = "sqlx=trace" },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task sets its log level" "$d"; rm -rf "$d"

# T-0053 G12: one container user (image USER 65532) + amd64 builds.
d=$(fresh); sed -i 's|    user                   = "65532:65532" # = USER of backend/Dockerfile (distroless nonroot); guardrail G12|    user                   = "10001"|' "$d/modules/platform/ecs.tf"
expect 1 "G12 api/worker task user differs from the image user" "$d"; rm -rf "$d"

d=$(fresh); sed -i '/    user                   = "65532:65532" # = USER of backend\/Dockerfile (distroless nonroot)$/d' "$d/modules/platform/bootstrap.tf"
expect 1 "G12 bootstrap task without a user (would run as the image default)" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|--platform linux/amd64|--platform linux/arm64|' "$d/deploy/build-images.sh"
expect 1 "G12 images built for another architecture" "$d"; rm -rf "$d"

# infra/ next to a backend/ whose Dockerfile runs as root (the check reads <infra>/../backend/Dockerfile).
d=$(mktemp -d); mv "$(fresh)" "$d/infra"; mkdir -p "$d/backend"
printf 'FROM x AS runtime-base\nUSER 0:0\n' > "$d/backend/Dockerfile"
expect 1 "G12 Dockerfile USER is not 65532" "$d/infra"; rm -rf "$d"

# T-0063 G13: the migrator URL is for the bootstrap task only.
# (a) the pre-T-0063 shape: a service execution role reads every app/* secret
d=$(fresh); sed -i 's|      resources = \[aws_secretsmanager_secret.app\[local.service_db_secret\[each.key\]\].arn\]|      resources = [for s in aws_secretsmanager_secret.app : s.arn]|' "$d/modules/platform/ecs.tf"
expect 1 "G13 service execution role reads every app secret" "$d"; rm -rf "$d"

# (b) an Allow naming the migrator URL in another policy
d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [aws_secretsmanager_secret.app["app/migrator-database-url"].arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 Allow on the migrator URL outside the bootstrap policy" "$d"; rm -rf "$d"

# (c) a wildcard secret ARN over app/*
d=$(fresh); printf '\ndata "aws_iam_policy_document" "wide" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["arn:aws:secretsmanager:me-central-1:000000000000:secret:dxhr-staging/app/*"]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 wildcard read over every app secret" "$d"; rm -rf "$d"

# (d) the api container maps the migrator URL
d=$(fresh); sed -i 's|{ name = "DATABASE_URL", valueFrom = aws_secretsmanager_secret.app\[local.service_db_secret\[each.key\]\].arn },|{ name = "DATABASE_URL", valueFrom = aws_secretsmanager_secret.app["app/migrator-database-url"].arn },|' "$d/modules/platform/ecs.tf"
expect 1 "G13 service container mapped to the migrator URL" "$d"; rm -rf "$d"

# (e) back to one shared execution role
d=$(fresh); sed -i 's|  execution_role_arn       = aws_iam_role.execution\[each.key\].arn|  execution_role_arn       = aws_iam_role.execution["api"].arn|' "$d/modules/platform/ecs.tf"
expect 1 "G13 task definitions share one execution role" "$d"; rm -rf "$d"

# (f) the explicit Deny removed
d=$(fresh); sed -i 's|sid       = "NeverTheMigratorUrl"|sid       = "Removed"|' "$d/modules/platform/ecs.tf"
expect 1 "G13 execution roles lose the migrator Deny" "$d"; rm -rf "$d"

# (g) deploy role may pass every execution role
d=$(fresh); sed -i 's|    resources = concat(\[for s in local.deploy_services : aws_iam_role.execution\[s\].arn\], \[for s in local.deploy_services : aws_iam_role.task\[s\].arn\])|    resources = concat([for r in aws_iam_role.execution : r.arn], [for s in local.deploy_services : aws_iam_role.task[s].arn])|' "$d/modules/platform/deploy_role.tf"
expect 1 "G13 deploy role passes every execution role" "$d"; rm -rf "$d"

if [ -d "$infra/envs/production" ]; then
  d=$(fresh); sed -i '/    migrator    = aws_cloudwatch_event_rule.migrator_url_read.name/d' "$d/envs/production/break_glass.tf"
  expect 1 "G13 production migrator-URL alert has no target" "$d"; rm -rf "$d"
fi

# T-0071 G13: role-passwords secret (security #91 N1) and the positive form against indirection (G13 h, N2/91-m1).
# Each (h*) seed passes the pre-T-0071 G13 (no literal secret name in an Allow / valueFrom).
d=$(fresh); sed -i 's|sid       = "NeverTheRolePasswords"|sid       = "Removed"|' "$d/modules/platform/ecs.tf"
expect 1 "G13 execution roles lose the role-passwords Deny" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "rp" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [aws_secretsmanager_secret.db_role_passwords.arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 Allow on the role passwords outside the bootstrap policy" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "DATABASE_URL", valueFrom = aws_secretsmanager_secret.app\[local.service_db_secret\[each.key\]\].arn },|{ name = "DATABASE_URL", valueFrom = "${aws_secretsmanager_secret.db_role_passwords.arn}:app_user::" },|' "$d/modules/platform/ecs.tf"
expect 1 "G13 service container mapped to the role passwords" "$d"; rm -rf "$d"

# (h1) the key comes from a variable / local, not a literal
d=$(fresh); printf '\ndata "aws_iam_policy_document" "ind" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [aws_secretsmanager_secret.app[var.extra_secret_key].arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h Allow with a variable app/* secret key" "$d"; rm -rf "$d"

# (h2) the service map gets a second source: a local holding the migrator key, merged in
d=$(fresh); sed -i 's|    worker = "app/worker-database-url"|    worker = local.mk|' "$d/modules/platform/ecs.tf"
printf '\nlocals {\n  mk = "app/migrator-database-url"\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h migrator key reaches service_db_secret through a local" "$d"; rm -rf "$d"

# (h3) the whole map through a local, then a loop over it
d=$(fresh); printf '\nlocals {\n  all_app = aws_secretsmanager_secret.app\n}\ndata "aws_iam_policy_document" "loop" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [for s in local.all_app : s.arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h whole app/* map through a local" "$d"; rm -rf "$d"

# (h4) an env root reads the module output in a policy
d=$(fresh); printf '\ndata "aws_iam_policy_document" "envleak" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = values(module.platform.app_secret_arns)\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 h env policy over module.platform.app_secret_arns" "$d"; rm -rf "$d"

# (h5) a jsonencode inline policy (no statement block) on the role-passwords output
d=$(fresh); printf '\nresource "aws_iam_role_policy" "inline" {\n  role   = "x"\n  policy = jsonencode({ Version = "2012-10-17", Statement = [{ Effect = "Allow", Action = "secretsmanager:GetSecretValue", Resource = module.platform.db_role_passwords_secret_arn }] })\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 h inline jsonencode policy on the role-passwords output" "$d"; rm -rf "$d"

# (h6) a local holding the role-passwords ARN
d=$(fresh); printf '\nlocals {\n  rp = aws_secretsmanager_secret.db_role_passwords.arn\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h role-passwords ARN in a local" "$d"; rm -rf "$d"

# neutral: one more output exposing the ARN map (an output is not a grant; its USE is what G13 h checks)
d=$(fresh); printf '\noutput "app_secret_arns_copy" {\n  value = module.platform.app_secret_arns\n}\n' >> "$d/envs/staging/outputs.tf"
expect 0 "G13 h neutral: another outputs.tf value line" "$d"; rm -rf "$d"

# T-0086 F1: more same-class indirections. Each (p*) seed passes the T-0071 G13 h.
# (p1) the secret-version resource (its .arn is the secret ARN)
d=$(fresh); printf '\ndata "aws_iam_policy_document" "ver" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [aws_secretsmanager_secret_version.db_role_passwords.arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h Allow on the role-passwords secret version" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals {\n  dbu = aws_secretsmanager_secret_version.app_database_url.arn\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h another bootstrap secret version in a local" "$d"; rm -rf "$d"

# (p2) a `value =` line in an outputs.tf that is NOT inside an output block
d=$(fresh); printf '\nlocals {\n  value = module.platform.db_role_passwords_secret_arn\n}\n' >> "$d/envs/staging/outputs.tf"
expect 1 "G13 h outputs.tf value line outside an output block" "$d"; rm -rf "$d"

# (p3) a new module output (name not in the fixed list) used by an env policy
d=$(fresh); printf '\noutput "rp_arn2" {\n  value = aws_secretsmanager_secret.db_role_passwords.arn\n}\n' >> "$d/modules/platform/outputs.tf"
printf '\ndata "aws_iam_policy_document" "newout" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [module.platform.rp_arn2]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 h env policy over a new module output of the role passwords" "$d"; rm -rf "$d"

# (p4) a wildcard secret ARN that covers <name>/db/role-passwords, with an interpolated or a literal env prefix
d=$(fresh); printf '\ndata "aws_iam_policy_document" "wdb" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["arn:${local.partition}:secretsmanager:*:*:secret:${local.name}/db/*"]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h wildcard secret ARN over db/*" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "wenv" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["arn:aws:secretsmanager:me-central-1:000000000000:secret:dxhr-staging-*"]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 h wildcard secret ARN over every env secret" "$d"; rm -rf "$d"

# (p5) the secret version's secret_id
d=$(fresh); printf '\ndata "aws_iam_policy_document" "sid" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [aws_secretsmanager_secret_version.db_role_passwords.secret_id]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h Allow on the role-passwords secret version secret_id" "$d"; rm -rf "$d"

# T-0087: wildcard forms that never spell the secret: segment. Each (q*) seed passes the T-0086 G13 h.
# (q1) wildcard resource segment
d=$(fresh); printf '\ndata "aws_iam_policy_document" "q1" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["arn:${local.partition}:secretsmanager:me-central-1:000000000000:*"]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h wildcard ARN without a secret segment (q1)" "$d"; rm -rf "$d"

# (q2) wildcard inside the resource-type segment, interpolated partition
d=$(fresh); printf '\ndata "aws_iam_policy_document" "q2" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["arn:${local.partition}:secretsmanager:*:*:secr*"]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 h wildcard ARN without a secret segment (q2)" "$d"; rm -rf "$d"

# (q3) the same form held in a local (line rule, outside any statement)
d=$(fresh); printf '\nlocals {\n  all_sm = "arn:${local.partition}:secretsmanager:*:*:*"\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h wildcard ARN without a secret segment in a local (q3)" "$d"; rm -rf "$d"

# (q4) every resource with a secret-value read, single-line and multi-line action lists
d=$(fresh); printf '\ndata "aws_iam_policy_document" "q4" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["*"]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h secret read on every resource (q4)" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "q4b" {\n  statement {\n    effect = "Allow"\n    actions = [\n      "logs:PutLogEvents",\n      "SecretsManager:Get*",\n    ]\n    resources = [\n      "*",\n    ]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 h secret read on every resource, multi-line lists (q4b)" "$d"; rm -rf "$d"

# (q5) not_resources / not_actions in an Allow
d=$(fresh); printf '\ndata "aws_iam_policy_document" "q5" {\n  statement {\n    actions       = ["secretsmanager:BatchGetSecretValue"]\n    not_resources = ["arn:${local.partition}:s3:::x"]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h secret read with not_resources (q5)" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "q5b" {\n  statement {\n    not_actions = ["iam:*"]\n    resources   = ["*"]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 h not_actions on every resource (q5b)" "$d"; rm -rf "$d"

# neutral: every-resource statements without a secret read, a Deny on every resource, other services' wildcards
d=$(fresh); printf '\ndata "aws_iam_policy_document" "qok" {\n  statement {\n    actions   = ["secretsmanager:ListSecrets", "ecr:GetAuthorizationToken"]\n    resources = ["*"]\n  }\n  statement {\n    effect    = "Deny"\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["*"]\n  }\n  statement {\n    actions   = ["ssm:GetParameter"]\n    resources = ["arn:${local.partition}:ssm:*:*:parameter/*", "arn:${local.partition}:logs:*:*:*"]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 0 "G13 h neutral: every-resource non-secret reads, Deny on every resource, other wildcard ARNs" "$d"; rm -rf "$d"

# neutral: a wildcard secret ARN that cannot cover a bootstrap-only name, and a new harmless module output
d=$(fresh); printf '\ndata "aws_iam_policy_document" "wok" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["arn:${local.partition}:secretsmanager:*:*:secret:${local.name}/connectors/jisr-*"]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
printf '\noutput "files_bucket_copy" {\n  value = aws_s3_bucket.files.id\n}\n' >> "$d/modules/platform/outputs.tf"
expect 0 "G13 h neutral: connectors wildcard ARN and a harmless new module output" "$d"; rm -rf "$d"

# T-0075 G14: ECR repositories (immutable, scanned, KMS, lifecycle) incl. bootstrap-migrate, which is never a service.
d=$(fresh); sed -i 's/image_tag_mutability = "IMMUTABLE"/image_tag_mutability = "MUTABLE"/' "$d/modules/platform/ecs.tf"
expect 1 "G14 ECR repository with mutable tags" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/scan_on_push = true/scan_on_push = false/' "$d/modules/platform/ecs.tf"
expect 1 "G14 ECR repository without scan on push" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/encryption_type = "KMS"/encryption_type = "AES256"/' "$d/modules/platform/ecs.tf"
expect 1 "G14 ECR repository without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_ecr_repository" "extra" {\n  name = "x"\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G14 second ECR repository without the settings" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/  ecr_repos = toset(concat(keys(var.services), \["bootstrap-migrate"\]))/  ecr_repos = toset(keys(var.services))/' "$d/modules/platform/ecs.tf"
expect 1 "G14 no repository for the bootstrap-migrate image" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/  for_each   = aws_ecr_repository.this/  for_each   = { for k, r in aws_ecr_repository.this : k => r if k != "bootstrap-migrate" }/' "$d/modules/platform/ecs.tf"
expect 1 "G14 lifecycle policy skips a repository" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/for s in \["api", "worker"\] : s if/for s in ["api", "worker", "bootstrap-migrate"] : s if/' "$d/modules/platform/ecs.tf"
expect 1 "G14 bootstrap-migrate rolled as a deploy service" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/^    worker = {$/    bootstrap-migrate = {\n      enabled = true\n    }\n    worker = {/' "$d/envs/staging/main.tf"
expect 1 "G14 bootstrap-migrate declared as an ECS service" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/^image_only="bootstrap-migrate"$/image_only=""/' "$d/deploy/deploy.sh"
expect 1 "G14 deploy.sh stops pushing the bootstrap image" "$d"; rm -rf "$d"

# PR #124 B1: bootstrap_migrate_image digest-only in the module and both roots.
for v in modules/platform/variables.tf envs/staging/variables.tf envs/production/variables.tf; do
  d=$(fresh); sed -i 's#\[a-z0-9._/-\]+@sha256:\[0-9a-f\]{64}\$"#[a-z0-9._/-]+(:[A-Za-z0-9._-]+|@sha256:[0-9a-f]{64})$"#' "$d/$v"
  expect 1 "G14 bootstrap_migrate_image accepts a tag pin ($v)" "$d"; rm -rf "$d"
done

# T-0082 G16: no literal partition in an ARN (comments are fine: production main.tf has one).
if [ -d "$infra/envs/production" ]; then
  d=$(fresh); sed -i 's|"arn:${local.partition}:iam::${var.aws_account_id}:role/|"arn:aws:iam::${var.aws_account_id}:role/|' "$d/envs/production/break_glass.tf"
  expect 1 "G16 break-glass role ARN with a literal aws partition" "$d"; rm -rf "$d"
fi
d=$(fresh); printf '\nlocals {\n  t82 = "arn:aws-us-gov:s3:::x"\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G16 literal aws-us-gov partition in a module" "$d"; rm -rf "$d"

d=$(fresh); printf '\naws ecs run-task --cluster c --task-definition dxhr-staging-bootstrap-migrate --overrides file://o.json\n' >> "$d/deploy/README.md"
expect 1 "G11 run-task with overrides in a runbook" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_secretsmanager_secret_version" "x" {\n  secret_id        = "x"\n  secret_string_wo = "hunter2hunter2"\n}\n' >> "$d/modules/platform/secrets.tf"
expect 1 "G4 literal write-only secret value" "$d"; rm -rf "$d"

d=$(fresh); sed -i '/kms_key_arn = var.kms_data_key_arn/d' "$d/monitoring/backup.tf"
expect 1 "G8 backup vault without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_sns_topic" "plain" {\n  name = "x"\n}\n' >> "$d/monitoring/alerts.tf"
expect 1 "G8 SNS topic without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_backup_plan" "x" {\n  rule {\n    copy_action { destination_vault_arn = "x" }\n  }\n}\n' >> "$d/monitoring/backup.tf"
mkdir -p "$d/envs/production"
expect 1 "G7 cross-region copy in monitoring" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/value = "terse"/value = "default"/' "$d/modules/platform/database.tf"
expect 1 "G10 verbose DB error log" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/value = "panic"/value = "error"/' "$d/modules/platform/database.tf"
expect 1 "G10 failing SQL logged" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/value = "ddl"/value = "all"/' "$d/modules/platform/database.tf"
expect 1 "G10 log_statement all" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["kms:Decrypt"]\n    resources = [aws_kms_key.data.arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G10 data key Decrypt without ViaService" "$d"; rm -rf "$d"

if [ -d "$infra/envs/production" ]; then
  d=$(fresh); printf '\nresource "aws_backup_plan" "dr" {\n  rule {\n    copy_action { destination_vault_arn = "x" }\n  }\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 cross-region backup copy" "$d"; rm -rf "$d"

  d=$(fresh); printf '\nvariable "fallback_region" {\n  default = "eu-west-1"\n}\n' >> "$d/envs/production/variables.tf"
  expect 1 "G7 non-KSA region in production variables" "$d"; rm -rf "$d"

  # P1: a second provider region (disaster-recovery alias outside KSA)
  d=$(fresh); printf '\nprovider "aws" {\n  alias  = "dr"\n  region = "eu-west-1"\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 second provider region in production" "$d"; rm -rf "$d"

  # P1b: the certificate alias re-pointed away from us-east-1
  d=$(fresh); sed -i 's/region              = "us-east-1"/region              = "eu-central-1"/' "$d/envs/production/main.tf"
  expect 1 "G7 us_east_1 alias pinned to another region" "$d"; rm -rf "$d"

  # P3: S3 replication of the files bucket
  d=$(fresh); printf '\nresource "aws_s3_bucket_replication_configuration" "files" {\n  bucket = "x"\n  role   = "x"\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 S3 replication in production" "$d"; rm -rf "$d"

  # P4: RDS automated-backup replication
  d=$(fresh); printf '\nresource "aws_db_instance_automated_backups_replication" "dr" {\n  source_db_instance_arn = "x"\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 RDS backup replication in production" "$d"; rm -rf "$d"

  # P5: backup copy_action inside the shared platform module (production consumes it)
  d=$(fresh); printf '\nresource "aws_backup_plan" "dr" {\n  rule {\n    copy_action { destination_vault_arn = "x" }\n  }\n}\n' >> "$d/modules/platform/database.tf"
  expect 1 "G7 cross-region copy in modules/platform" "$d"; rm -rf "$d"

  # Read replica in a module
  d=$(fresh); printf '\nresource "aws_db_instance" "replica" {\n  replicate_source_db = "x"\n  storage_encrypted   = true\n}\n' >> "$d/modules/platform/database.tf"
  expect 1 "G7 read replica in modules/platform" "$d"; rm -rf "$d"

  # AWS provider v6 resource-level region override
  d=$(fresh); printf '\nresource "aws_s3_bucket" "elsewhere" {\n  region = "eu-west-1"\n  bucket = "x"\n}\nresource "aws_s3_bucket_server_side_encryption_configuration" "elsewhere" {\n  bucket = aws_s3_bucket.elsewhere.id\n}\n' >> "$d/modules/platform/storage.tf"
  expect 1 "G7 resource-level region override" "$d"; rm -rf "$d"

  # Hard deny-list removed from the region validation
  d=$(fresh); sed -i 's/!can(regex(local.non_ksa_region_regex, var.aws_region))/true/' "$d/envs/production/variables.tf"
  expect 1 "G7 production region deny-list not applied" "$d"; rm -rf "$d"

  # verify-region.sh drifts from the Terraform deny-list
  d=$(fresh); sed -i 's/me-(central|south)-1|//' "$d/envs/production/verify-region.sh"
  expect 1 "G7 verify-region.sh deny-list differs" "$d"; rm -rf "$d"

  # P7 / P8: literal passwords in a container env value / inside a DB URL
  d=$(fresh); printf '\nlocals { env = [{ name = "DB_PASSWORD", value = "hunter2hunter2" }] }\n' >> "$d/envs/production/main.tf"
  expect 1 "G4 literal *PASSWORD env value" "$d"; rm -rf "$d"

  d=$(fresh); printf '\nlocals { url = "postgres://app_user:S3cretS3cret@db.internal:5432/x" }\n' >> "$d/envs/production/main.tf"
  expect 1 "G4 credentials inside a URL" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/db_multi_az              = true/db_multi_az              = false/' "$d/envs/production/main.tf"
  expect 1 "G9 production DB not Multi-AZ" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/backup_vault_lock             = true/backup_vault_lock             = false/' "$d/envs/production/main.tf"
  expect 1 "G9 production vault lock off" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/enable_execute_command = false/enable_execute_command = true/' "$d/modules/platform/ecs.tf"
  expect 1 "G9 ECS exec turned on" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's|# NO logConfiguration on purpose.*|logConfiguration = { logDriver = "awslogs" }|' "$d/envs/production/break_glass.tf"
  expect 1 "G9 break-glass task logs to CloudWatch" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's|{ name = "PGPASSWORD", valueFrom = .*|{ name = "PGPASSWORD", value = "x" },|' "$d/envs/production/break_glass.tf"
  expect 1 "G9 break-glass password as plain env" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's|sid       = "Inspect"|sid = "Inspect"\n    actions = ["secretsmanager:GetSecretValue"]|' "$d/envs/production/break_glass.tf"
  expect 1 "G9 human break-glass role reads secrets" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/logging = "NONE"/logging = "DEFAULT"/' "$d/modules/platform/ecs.tf"
  expect 1 "G9 exec session logging on" "$d"; rm -rf "$d"

  # Review S1: bootstrap exec role excluded from the secret-read alert, but its replacement alert dropped.
  d=$(fresh); sed -i '/    bs_run      = aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.name/d' "$d/envs/production/break_glass.tf"
  expect 1 "G11 bootstrap run-outside-state-machine alert has no target" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/"bootstrap_definition_changed"/"bootstrap_changed_renamed"/' "$d/envs/production/break_glass.tf"
  expect 1 "G11 bootstrap definition-changed alert missing" "$d"; rm -rf "$d"
fi

# T-0067: production EventBridge alert patterns matched offline against sample CloudTrail events (needs jq).
if ! mine; then :
elif out=$(bash "$here/test-event-patterns.sh" 2>&1); then pass=$((pass+1)); echo "ok   event patterns ($(tail -n1 <<<"$out"))"
else failn=$((failn+1)); echo "FAIL event patterns"; echo "$out" | sed 's/^/     /'; fi

if [ "$shard_n" -eq 1 ]; then
  echo "guardrail tests: $pass passed, $failn failed"
else
  # A shard that ran nothing proves nothing (e.g. n larger than the number of tests).
  [ $((units - skipn)) -gt 0 ] || { failn=$((failn+1)); echo "FAIL shard $shard ran no test ($units tests in total)"; }
  echo "guardrail tests: $pass passed, $failn failed (shard $shard: $((units - skipn)) of $units tests, the other $skipn in the other shards)"
fi
[ "$failn" -eq 0 ]
