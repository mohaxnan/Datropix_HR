#!/usr/bin/env bash
# Offline guardrail checks for infra/ (no cloud access needed). Exit 1 on the first class of violation
# found, listing every hit. Usage: infra/scripts/check-guardrails.sh [infra-dir]   (default: infra)
#
# What it enforces (CONSTRAINTS §4/§6, ADR-0004, PDPL Phase 1):
#   G0 fail closed on Terraform text the rules cannot read: no *.tf.json / override.tf / *_override.tf /
#      *.tofu(.json) file under infra/, and every block header is canonical ASCII after canon() (T-0062 round 3);
#      every path under infra/ is [A-Za-z0-9._/-] only and no *.tf file has a UTF-8 BOM (T-0062 round 4);
#      every module source is a ./ or ../ path to a directory inside infra/ (no .terraform), no symlink under
#      infra/ (T-0062 round 5); no module block and no JSON form in terraform test files, root path checked
#      under LC_ALL=C (T-0077); no import / moved / removed block, no one-line resource / data block with an
#      argument (PR #132 B2 / N3)
#   G1 staging is declared synthetic-only and its region is UAE (me-central-1) or a listed KSA code
#   G2 no connector secret (HR system / ClickUp / Drive) is declared or referenced in staging
#   G3 staging seed data may only come from a path containing "synthetic"
#   G4 no secret material in infra files (AWS keys, private keys, literal passwords incl. *PASSWORD
#      container env values and credentials inside URLs)
#   G5 no state, tfvars (incl. *.tfvars.json) or backend.hcl files inside infra/ (they stay on the operator machine)
#   G6 encryption at rest, per resource block: every RDS instance/cluster has a literal storage_encrypted = true,
#      every S3 bucket has an SSE config in the same directory that references it, every CloudWatch log group
#      has a KMS key reference (aws_kms_key.<x>.arn, or var.<x> declared nullable = false without default, so
#      never null); read with every HCL comment form removed, brackets in strings ignored and block headers
#      canonicalised (T-0062)
#   G7 production (+ the modules it consumes): no cross-region backup copy / S3 or RDS replication, no
#      non-KSA region literal in its variables, no second provider region (only the us_east_1 certificate
#      alias), no resource-level region override
#   G8 every AWS Backup vault and SNS topic is encrypted with a KMS key
#   G9 ECS exec is a literal false everywhere; production: Multi-AZ DB, deletion protection, not synthetic,
#      vault lock, break-glass task rules
#   G10 no personal data from the DB into logs (log_error_verbosity terse, log_min_error_statement panic,
#       no log_statement all/mod); every identity statement that can kms:Decrypt (any spelling / wildcard) on
#       anything but a named non-data key, and every non-root decrypt in the data key's policy (incl. every
#       document merged into it, and not_principals), has a positive kms:ViaService condition ("root" = this
#       account only); IAM policy text only from aws_iam_policy_document; no kms grant with Decrypt
#       (T-0047, T-0062). T-0078: kms:ReEncryptFrom counts as Decrypt everywhere (statements and grants);
#       kms:CreateGrant counts too unless limited by kms:GrantOperations / kms:GrantIsForAWSResource
#   G11 bootstrap-migrate task: every credential via secrets.valueFrom (never a plain env value), no task role,
#       entryPoint set, no PG*/SSL/log-level env; it runs ONLY through its Terraform state machine (pinned
#       task-definition revision, no Overrides, no input paths); the deploy role has no ecs:RunTask, no PassRole
#       on the bootstrap execution role, and states: grants only on that state machine with actions allow-listed
#       to StartExecution / DescribeExecution / DescribeStateMachine (no wildcard; T-0067: also case-insensitive,
#       service wildcards such as st*:*, not_actions, non-literal lists; StartExecution only on the state machine
#       ARN); no RunTask grant on any family wildcard; no RunTask --overrides in infra docs/scripts
#   G12 app containers (api/worker task definitions in ecs.tf, bootstrap task) run as user "65532:65532" = the
#       USER of backend/Dockerfile; the deploy builds linux/amd64 images and checks the same user (T-0053)
#   G13 the migrator DB URL (app/migrator-database-url, role app_migrator) is reachable ONLY by the bootstrap task:
#       no Allow statement outside bootstrap.tf's bootstrap_execution policy names it; no Allow on every app/*
#       secret at once (for-loop / values() / splat / wildcard ARN); no container outside bootstrap.tf maps it;
#       execution roles are per service and the deploy role passes only local.deploy_services roles; production
#       alerts on any other read (T-0063). T-0071: the same for the role-passwords secret (<name>/db/role-passwords),
#       plus a POSITIVE form against indirection (h): outside bootstrap.tf, a bootstrap-only secret (by literal
#       name, resource reference or module output) may appear only inside a Deny statement, an outputs.tf `value`,
#       the secrets.tf key line or the production event_pattern_vars; an `aws_secretsmanager_secret.app` reference
#       is either a literal key or exactly `[local.service_db_secret[each.key]]`
#   G14 ECR repositories (T-0075) · G15 IAM attachments (T-0077) — described at their sections below
#   G16 no literal partition in an ARN (arn:aws:…): use ${local.partition} (T-0082)
set -uo pipefail

root="${1:-infra}"
fail=0
say() { printf '%s\n' "$*"; }
bad() { say "FAIL $1: $2"; fail=1; }

tf_files() { find "$root" -name '*.tf' -not -path '*/.terraform/*' "$@"; }

# hcl_strip <file>: print the file with every HCL comment removed (`#` and `//` to end of line, `/* … */`
# across lines) and every heredoc body blanked (the opening line keeps "<<ID" so rules can see a heredoc).
# Text inside "strings" (incl. ${…} / %{…} with nested strings) is kept, EXCEPT that every bracket character
# { } [ ] ( ) in the literal part of a string becomes "~": the rules count brackets to find block / list ends,
# and a bracket inside a string value must not move them (T-0062 review B1). Interpolations keep their
# brackets (they are code and balanced); the `$${` / `%%{` escapes are literal text. Block headers of
# resource / data / module / variable / output / provider / dynamic are rewritten to the canonical quoted
# form (`resource aws_kms_key data {` -> `resource "aws_kms_key" "data" {`, top-level ones without indent),
# because Terraform accepts identifier labels and `terraform fmt` does not quote them (review B2).
# One output line per input line, so line numbers stay true. Every block-counting rule reads this instead of
# the raw file (T-0062: trailing comments and `//` / `/* */` comments used to satisfy a requirement).
strip_cache="$(mktemp -d)"; trap 'rm -rf "$strip_cache"' EXIT
hcl_strip() { # each file is stripped once per run (cached), the rules read it many times
  local c
  c="$strip_cache/$(printf '%s' "$1" | tr '/' '_')"
  [ -f "$c" ] || hcl_strip_raw "$1" > "$c"
  cat "$c"
}
hcl_strip_raw() {
  awk '
    # canon: a block header with quoted or identifier labels -> keyword "l1" "l2" {   (review B2)
    function canon(s,   ind, kw, rest, labs, l, nl) {
      match(s, /^[ \t]*/); ind = substr(s, 1, RLENGTH); rest = substr(s, RLENGTH + 1)
      match(rest, /^[a-z]+/); kw = substr(rest, 1, RLENGTH); rest = substr(rest, RLENGTH + 1)
      labs = ""; nl = 0
      while (1) {
        sub(/^[ \t]+/, "", rest)
        if (match(rest, /^"[^"\\]*"/)) l = substr(rest, 2, RLENGTH - 2)
        else if (match(rest, /^[A-Za-z_][A-Za-z0-9_-]*/)) l = substr(rest, 1, RLENGTH)
        else break
        rest = substr(rest, RLENGTH + 1); labs = labs " \"" l "\""; nl++
      }
      if (nl == 0 || substr(rest, 1, 1) != "{") return s
      if (kw != "dynamic") ind = ""
      return ind kw labs " " rest
    }
    BEGIN { blk = 0; hd = ""; sp = 0 }
    {
      line = $0
      if (hd != "") { t = line; gsub(/^[ \t]+|[ \t\r]+$/, "", t); if (t == hd) hd = ""; print ""; next }
      if (!blk && sp == 0 && line !~ /[#\/<"]/) out = line   # fast path: no comment, heredoc or string
      else {
      out = ""; n = length(line); i = 1
      while (i <= n) {
        c = substr(line, i, 1); c2 = substr(line, i, 2)
        if (blk) { if (c2 == "*/") { blk = 0; i += 2 } else i++; continue }
        top = (sp > 0) ? st[sp] : "C"
        if (top == "S") {
          if (c == "\\") { out = out c2; i += 2; continue }
          c3 = substr(line, i, 3)
          if (c3 == "$${" || c3 == "%%{") { out = out substr(c3, 1, 2) "~"; i += 3; continue }   # escaped, literal
          if (c2 == "${" || c2 == "%{") { st[++sp] = "I"; bd[sp] = 0; out = out c2; i += 2; continue }
          if (c == "\"") sp--
          else if (index("{}[]()", c)) c = "~"   # review B1: a bracket in string text is not structure
          out = out c; i++; continue
        }
        if (c == "\"") { st[++sp] = "S"; out = out c; i++; continue }
        if (top == "I") {
          if (c == "{") bd[sp]++
          else if (c == "}") { if (bd[sp] == 0) sp--; else bd[sp]-- }
          out = out c; i++; continue
        }
        if (c == "#" || c2 == "//") break
        if (c2 == "/*") { blk = 1; i += 2; continue }
        if (c2 == "<<" && match(substr(line, i), /^<<-?[A-Za-z_][A-Za-z0-9_]*[ \t\r]*$/)) {
          hd = substr(line, i); sub(/^<<-?/, "", hd); sub(/[ \t\r]+$/, "", hd); out = out "<<" hd; break
        }
        out = out c; i++
      }
      }
      if (sp == 0 && out ~ /^[ \t]*(resource|data|module|variable|output|provider|dynamic)([ \t]|")/) out = canon(out)
      print out
    }' "$1"
}

# --- G0 --- fail closed on Terraform text the rules below cannot read (T-0062 round 3, review R1/R2)
# (a) Every configuration file Terraform loads must be a plain *.tf file the rules read. JSON syntax
#     (*.tf.json), override files (override.tf, *_override.tf, also as .tf.json — Terraform MERGES them into
#     blocks of other files, and several rules read one file by path) and OpenTofu forms (*.tofu, *.tofu.json)
#     are not allowed anywhere under infra/.
hits=$(find "$root" -not -path '*/.terraform/*' \( -name '*.tf.json' -o -name 'override.tf' -o -name '*_override.tf' \
         -o -name '*.tofu' -o -name '*.tofu.json' \) -print 2>/dev/null || true)
[ -z "$hits" ] || bad G0 "Terraform file form the guardrails do not read (JSON syntax / override / OpenTofu) — use plain *.tf:
$hits"
# (c) Every path under infra/ (and the infra dir argument itself) uses only [A-Za-z0-9._/-] (LC_ALL=C). The rules
#     below iterate `for f in $(tf_files)`: a space / tab / newline splits a path and a glob character (* ? [)
#     expands it, so the file is silently never read, while Terraform loads it (T-0062 round 4, review R3 / Q1).
#     find -name tests each path component (every directory is visited too); a newline in a name is caught
#     because the bracket expression matches it.
# T-0077 item 7: the root test uses `tr` under LC_ALL=C (a bash `case` bracket range follows the caller's locale,
# and a newline in the path is caught too). A Windows drive path (C:/…) has ":" and fails on purpose: run the
# guard on a relative or POSIX path (CI: `infra`; locally inside a container on the mounted dir).
# (the trailing "x" sentinel: $(…) would strip a leftover newline and hide it)
[ "$(printf '%s' "$root" | LC_ALL=C tr -d 'A-Za-z0-9._/-'; printf x)" = x ] \
  || bad G0 "infra dir path has a character outside [A-Za-z0-9._/-] (use a relative or POSIX path, not C:/…): $root"
hits=$(LC_ALL=C find "$root" -mindepth 1 -name .terraform -prune -o -name '*[!A-Za-z0-9._-]*' -print 2>/dev/null || true)
[ -z "$hits" ] || bad G0 "path with a character outside [A-Za-z0-9._/-] (the rules split / glob-expand it and never read it) — rename it:
$hits"
# (d) No UTF-8 byte-order mark in a *.tf file: HCL strips a leading BOM, but it hides line 1 from every
#     ^-anchored rule (claude-security round 3, N-BOM). find -exec: no path splitting.
hits=$(tf_files -exec env LC_ALL=C grep -l $'\xef\xbb\xbf' {} + 2>/dev/null || true)
[ -z "$hits" ] || bad G0 "UTF-8 byte-order mark in a Terraform file (hides the first line from the rules) — save without BOM:
$hits"
# (b) After canonicalisation every block header is ASCII `keyword "label" ["label"] {` (dynamic: any indent).
#     A header canon() could not parse (escape in a quoted label, non-ASCII identifier, …) is valid Terraform
#     but no rule would see the block, so it fails. LC_ALL=C: a letter class must never match a non-ASCII byte.
#     A line starts a header when a block keyword is followed by a quote or by whitespace and anything but "="
#     (an attribute such as `variable = "kms:ViaService"`) — over-inclusive on purpose.
for f in $(tf_files); do
  hits=$(hcl_strip "$f" | LC_ALL=C awk -v file="$f" '
    /^[ \t]*(resource|data|module|variable|output|provider|dynamic)("|[ \t]+[^ \t=])/ &&
    !/^(resource|data|module|variable|output|provider) "[A-Za-z0-9_-]+"( "[A-Za-z0-9_-]+")? [{]/ &&
    !/^[ \t]*dynamic "[A-Za-z0-9_-]+" [{]/ { print file ":" NR ": " $0 }')
  [ -z "$hits" ] || bad G0 "block header in a form the guardrails cannot parse (use \"plain_ascii\" labels, no escapes):
$hits"
done
# (e) Terraform loads module code from wherever `module.source` points; the rules read only files under infra/
#     outside .terraform/ (T-0062 round 5, claude-security R4 / claude-qa N9). So every module block must have
#     exactly one direct `source = "./…"` or `"../…"` attribute line (components [A-Za-z0-9._-] only) that
#     resolves (lexically) to an existing directory inside infra/ with no .terraform component. Registry, git::,
#     http(s), s3::, absolute and escaping paths fail. A one-line module block, a missing or non-literal source
#     fails too. Symlinks under infra/ fail (find does not descend into a linked directory, so a "local" source
#     through one is never read).
[ -L "$root" ] && bad G0 "infra dir is a symlink: $root"
hits=$(find "$root" -mindepth 1 -name .terraform -prune -o -type l -print 2>/dev/null || true)
[ -z "$hits" ] || bad G0 "symlink under infra/ (the rules do not follow it, Terraform does) — use a real file or directory:
$hits"
mod_src_bad=""
for f in $(tf_files); do
  # one line per module block: <header line>|<source value, or <none> / <many> / <one-line>>
  srcs=$(hcl_strip "$f" | awk '
    function flush() { if (inmod) print hl "|" ((ns == 1) ? sv : (ns == 0 ? "<none>" : "<many>")) }
    !inmod && /^module "[A-Za-z0-9_-]+" [{]/ {
      rest = $0; sub(/^module "[A-Za-z0-9_-]+" [{]/, "", rest)
      if (rest !~ /^[ \t\r]*$/) { print NR "|<one-line>"; next }
      inmod = 1; depth = 1; ns = 0; sv = ""; hl = NR; next
    }
    inmod {
      line = $0
      if (depth == 1 && line ~ /^[ \t]*source[ \t]*=/) {
        v = line; sub(/^[ \t]*source[ \t]*=[ \t]*/, "", v); sub(/[ \t\r]+$/, "", v); ns++; sv = v
      }
      o = gsub(/[{[(]/, "&", line); c = gsub(/[]})]/, "&", line); depth += o - c
      if (depth <= 0) { flush(); inmod = 0 }
    }
    END { flush() }')
  [ -n "$srcs" ] || continue
  rel="${f#"$root"/}"; fdir=""; case "$rel" in */*) fdir="${rel%/*}" ;; esac
  while IFS='|' read -r ln v; do
    why=""
    if ! LC_ALL=C grep -Eq '^"\.\.?(/[A-Za-z0-9._-]+)+"$' <<<"$v"; then
      why="not a quoted ./ or ../ path with [A-Za-z0-9._-] components"
    else
      p="${v#\"}"; p="${p%\"}"; stack="$fdir"
      IFS='/' read -r -a parts <<<"$p"
      for c in "${parts[@]}"; do
        case "$c" in
          .) ;;
          ..) if [ -z "$stack" ]; then why="resolves outside the infra dir"; break; fi
              case "$stack" in */*) stack="${stack%/*}" ;; *) stack="" ;; esac ;;
          .terraform) why="goes through a .terraform directory"; break ;;
          *) stack="${stack:+$stack/}$c" ;;
        esac
      done
      if [ -z "$why" ]; then
        case "/$stack/" in */.terraform/*) why="resolves into a .terraform directory" ;; esac
      fi
      if [ -z "$why" ] && [ -z "$stack" ]; then why="resolves to the infra dir itself"; fi
      if [ -z "$why" ] && [ ! -d "$root/$stack" ]; then why="resolves to $stack, which is not a directory"; fi
    fi
    [ -z "$why" ] || mod_src_bad="$mod_src_bad
$f:$ln: source $v — $why"
  done <<<"$srcs"
done
[ -z "$mod_src_bad" ] || bad G0 "module source outside the files the guardrails read (only ./ or ../ paths to a directory inside infra/):$mod_src_bad"
# (f) T-0077 item 6: `terraform test` files may not load other code. A `module { source = … }` block inside a run
#     block (or a run of a module elsewhere) is not covered by (e), so it is not allowed in any *.tftest.hcl;
#     tests run the configuration of their own directory only. The JSON test form (*.tftest.json) is not read by
#     the rules either and fails like (a). Test files are never applied, but a module they load is code the
#     guard never read (claude-security R4 class), so fail closed.
hits=$(find "$root" -not -path '*/.terraform/*' -name '*.tftest.json' -print 2>/dev/null || true)
[ -z "$hits" ] || bad G0 "Terraform test file in JSON form (the guardrails do not read it) — use *.tftest.hcl:
$hits"
hits=$(find "$root" -not -path '*/.terraform/*' -name '*.tftest.hcl' -exec awk '
    { line=$0; sub(/#.*/, "", line); sub(/\/\/.*/, "", line) }
    line ~ /(^|[^A-Za-z0-9_])module[[:space:]]*[{]/ { print FILENAME ":" FNR ": " $0 }' {} + 2>/dev/null || true)
[ -z "$hits" ] || bad G0 "module block in a terraform test file (tests may only run their own directory):
$hits"
# (g) PR #132 B2: no import / moved / removed block under infra/. They re-bind state: an import can make a
#     second aws_iam_role resource adopt the deploy role, a moved block can rename aws_iam_role.deploy away from
#     deploy_role.tf, and the IAM rules (G11/G15) would then read the wrong resource. Imports stay one-off
#     operator CLI work (runbook). Any indent, so a block nested anywhere also fails.
for f in $(tf_files); do
  hits=$(hcl_strip "$f" | LC_ALL=C awk -v file="$f" '
    /^[ \t]*(import|moved|removed)[ \t]*[{]/ { print file ":" NR ": " $0 }')
  [ -z "$hits" ] || bad G0 "import / moved / removed block (state re-binding is operator CLI work, not code):
$hits"
done
# (h) PR #132 N3: no one-line resource / data block. HCL allows `resource "t" "n" { arg = v }` (one argument);
#     the rules read attributes one per line, so the argument would be invisible. An empty `{}` is fine
#     (data "aws_caller_identity" "current" {}). Modules: (e).
for f in $(tf_files); do
  hits=$(hcl_strip "$f" | LC_ALL=C awk -v file="$f" '
    /^(resource|data) "[A-Za-z0-9_-]+" "[A-Za-z0-9_-]+" [{]/ {
      rest = $0; sub(/^(resource|data) "[A-Za-z0-9_-]+" "[A-Za-z0-9_-]+" [{]/, "", rest)
      if (rest !~ /^[ \t\r]*([}][ \t\r]*)?$/) print file ":" NR ": " $0 }')
  [ -z "$hits" ] || bad G0 "one-line resource / data block with an argument (the rules read one attribute per line) — write it over several lines:
$hits"
done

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
         -o -name '*.tfvars' -o -name '*.tfvars.json' -o -name 'backend.hcl' -o -name '*.tfplan' \) -print 2>/dev/null || true)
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
# must have a DIRECT attribute line (block depth 1, no brace on the line) that matches <required ERE> on the
# comment-free text (hcl_strip). The required ERE is anchored to the whole line, so `= true ? false : false`,
# `= true && var.x`, `= null` or a value hidden in a trailing / `//` / `/* */` comment never satisfy it (T-0062).
block_require() {
  hcl_strip "$1" | awk -v file="$1" -v gate="$2" -v rt="$3" -v want="$4" -v msg="$5" '
    !inb && $0 ~ ("^[[:space:]]*resource[[:space:]]+\"(" rt ")\"[[:space:]]+\"") { inb=1; depth=0; has=0; start=NR }
    inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m; if (depth==1 && n==0 && m==0 && $0 ~ want) has=1;
          if (depth<=0 && (n>0||m>0)) { if (!has) { print "FAIL " gate ": " file ":" start ": " msg; bad=1 } inb=0 } }
    END { exit bad }'
}
for f in $(tf_files); do
  # literal true only, nothing after it: a variable or an expression could be false in one environment
  block_require "$f" G6 'aws_db_instance|aws_rds_cluster' '^[[:space:]]*storage_encrypted[[:space:]]*=[[:space:]]*true[[:space:]]*$' \
    "database without storage_encrypted = true (literal, nothing else on the line)" || fail=1
  # a key ARN reference aws_kms_key.<x>[…].arn, or var.<x> whose declaration cannot be null (checked below);
  # no null, no "", no conditional / function, no local / module / data value (any of them can be null —
  # review N1, T-0062 round 2)
  block_require "$f" G6 'aws_cloudwatch_log_group' '^[[:space:]]*kms_key_id[[:space:]]*=[[:space:]]*(aws_kms_key[.][A-Za-z0-9_-]+([[][A-Za-z0-9_."-]*[]])?[.]arn|var[.][A-Za-z0-9_]+)[[:space:]]*$' \
    "log group without kms_key_id = aws_kms_key.<x>.arn or var.<x> (null, \"\", conditionals, locals, module outputs and comments do not count)" || fail=1
done
# A log-group key from var.<x>: the variable in the same directory has `nullable = false` and no default, so
# the caller must pass a non-null value (Terraform rejects null for such a variable).
for dir in $(tf_files -exec dirname {} \; | sort -u); do
  for f in "$dir"/*.tf; do hcl_strip "$f"; done | awk -v dir="$dir" '
    /^resource "aws_cloudwatch_log_group" "/ { inb=1; d=0 }
    inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m
          if (d==1 && n==0 && m==0 && match($0, /^[[:space:]]*kms_key_id[[:space:]]*=[[:space:]]*var[.][A-Za-z0-9_]+/)) {
            v=substr($0, RSTART, RLENGTH); sub(/.*var[.]/, "", v); used[v]=1 }
          if (d<=0 && (n>0||m>0)) inb=0 }
    /^variable "/ { vn=$0; sub(/^variable "/, "", vn); sub(/".*/, "", vn); inv=1; vd=0 }
    inv { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); vd+=n-m
          if (vd==1 && n==0 && m==0 && $0 ~ /^[[:space:]]*nullable[[:space:]]*=[[:space:]]*false[[:space:]]*$/) nn[vn]=1
          if (vd==1 && $0 ~ /^[[:space:]]*default[[:space:]]*=/) df[vn]=1
          if (vd<=0 && (n>0||m>0)) inv=0 }
    END { for (v in used) if (!(v in nn) || (v in df)) { print "FAIL G6: " dir ": log group kms_key_id = var." v " can be null (declare it with nullable = false and no default)"; bad=1 }
          exit bad }' || fail=1
done
# Every aws_s3_bucket needs an SSE configuration IN THE SAME DIRECTORY whose direct attribute
# `bucket = aws_s3_bucket.<name>.id|bucket` references it; a same-named SSE config in another module, or a
# reference inside a comment, does not count.
for dir in $(tf_files -exec dirname {} \; | sort -u); do
  stripped=$(for f in "$dir"/*.tf; do hcl_strip "$f"; done)
  buckets=$(grep -o 'resource "aws_s3_bucket" "[a-zA-Z_0-9-]*"' <<<"$stripped" \
              | sed -E 's/.*"([a-zA-Z_0-9-]+)"$/\1/' | sort -u)
  [ -n "$buckets" ] || continue
  sse=$(awk '/resource "aws_s3_bucket_server_side_encryption_configuration"/ { ins=1; d=0 }
             ins { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m; if (d==1 && n==0 && m==0) print; if (d<=0 && (n>0||m>0)) ins=0 }' <<<"$stripped")
  for b in $buckets; do
    # here-string, not a pipe: with pipefail, `printf | grep -q` can report SIGPIPE as a failure
    grep -Eq "^[[:space:]]*bucket[[:space:]]*=[[:space:]]*aws_s3_bucket\\.$b\\.(id|bucket)[[:space:]]*\$" <<<"$sse" \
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
    hcl_strip "$f" | awk -v file="$f" '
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
      END { exit bad }' || fail=1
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
    grep -q 'secretsmanager:GetSecretValue' <<<"$(awk '/data "aws_iam_policy_document" "break_glass" \{/,/^}/' "$bg")" \
      && bad G9 "the human break-glass role must not read secrets itself"
  fi
  # Exec session output must not be logged anywhere.
  grep -Eq 'logging[[:space:]]*=[[:space:]]*"NONE"' "$root/modules/platform/ecs.tf" \
    || bad G9 "ECS cluster execute_command_configuration logging must be NONE"
fi

# --- G8 --- backups + alerts encrypted with KMS (T-0015)
for f in $(tf_files); do
  hcl_strip "$f" | awk -v file="$f" '
    /resource "aws_backup_vault" / { inb=1; want="kms_key_arn"; has=0; depth=0 }
    /resource "aws_sns_topic" /    { inb=1; want="kms_master_key_id"; has=0; depth=0 }
    inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m; if (index($0, want)) has=1;
          if (depth==0 && (n>0||m>0)) { if (!has) { print "FAIL G8: " file ": " want " missing (backup vault / alert topic must use KMS)"; bad=1 } inb=0 } }
    END { exit bad }' || fail=1
done

# --- G10 --- no personal data from the database into logs; data key only via a named service
for f in $(tf_files); do
  if grep -q 'resource "aws_db_parameter_group"' "$f"; then
    # here-strings, not pipes: with pipefail a `| grep -q` can report SIGPIPE and skip a `&& bad` (T-0062)
    grep -Eq 'name[[:space:]]*=[[:space:]]*"log_error_verbosity"' "$f" \
      && grep -Eq 'value[[:space:]]*=[[:space:]]*"terse"' <<<"$(grep -A1 -E '"log_error_verbosity"' "$f")" \
      || bad G10 "$f: DB parameter group must set log_error_verbosity = terse (error DETAIL carries row values)"
    grep -Eq 'value[[:space:]]*=[[:space:]]*"panic"' <<<"$(grep -A1 -E '"log_min_error_statement"' "$f")" \
      || bad G10 "$f: DB parameter group must set log_min_error_statement = panic (failing SQL may embed values)"
    grep -Eq 'value[[:space:]]*=[[:space:]]*"(all|mod)"' <<<"$(grep -A1 -E '"log_statement"' "$f")" \
      && bad G10 "$f: log_statement all/mod would log statement values"
  fi
done
# kms:Decrypt needs kms:ViaService (T-0047, hardened in T-0062 — read on the comment-free text):
#  (a) IDENTITY statements (no principals block, effect Allow) that can decrypt — any action that matches
#      kms:Decrypt as an IAM pattern, case-insensitive (kms:decrypt, KMS:De*, kms:*crypt, kms:*, "*", k*:*),
#      not_actions, or actions that are not a literal list — must carry a condition
#      { test = StringEquals|StringLike, variable = kms:ViaService, values without "*" }. The ONLY resources
#      exempt are named non-data keys (every resource is aws_kms_key.<x>.arn with x != data). So "*",
#      kms:*:key/* ARNs, not_resources, locals / variables / module outputs (aliases of the data key) all
#      need the condition: the data key's policy delegates to IAM (root kms:*), so "*" reaches it.
#  (b) KEY POLICY of the data key (the policy document of aws_kms_key.data / of every aws_kms_key_policy, and
#      every document those pull in, transitively): a decrypt-capable statement whose principals are not only
#      THIS account's root (arn:…:iam::${local.account_id | var.aws_account_id | data.aws_caller_identity.<x>
#      .account_id}:root) needs the condition too; not_principals never counts as root.
#  (c) IAM policy text only from aws_iam_policy_document: every policy / assume_role_policy / inline_policy /
#      policy_document / access_policies / source_policy_documents / override_policy_documents / source_json /
#      override_json value is only
#      data.aws_iam_policy_document.<x>[…].json references (no jsonencode, heredoc, file(), string, variable),
#      so (a)/(b) see every statement. aws_ecr_lifecycle_policy.policy is not IAM and is skipped.
#  (d) no aws_kms_grant that allows Decrypt (a grant has no kms:ViaService).
#  T-0078 (claude-security ruling + claude-orch decision on issue 2026-12-10_2359 item 1): "decrypt-capable" in
#      (a)/(b)/(d) also means kms:ReEncryptFrom (ReEncrypt moves data-key ciphertext to a key the caller can
#      decrypt; kms:ReEncryptTo alone is Encrypt-like and out of scope). kms:CreateGrant in (a)/(b) is
#      decrypt-capable too (the caller grants itself Decrypt) unless the statement has kms:ViaService, or a
#      condition { test = ForAllValues:StringEquals, variable = kms:GrantOperations, literal values without
#      Decrypt / ReEncryptFrom } or { test = Bool, variable = kms:GrantIsForAWSResource, values = ["true"] }.
#      A GrantOperations limit never exempts Decrypt / ReEncryptFrom in the same statement (ForAllValues is
#      true when the key is absent, as it is on a Decrypt request). Key-policy writes (kms:PutKeyPolicy) → T-0079.
# Known exception (reviewed, own follow-up): the AWS Backup service role statement "BackupServiceDataKey"
# in <infra>/monitoring/backup.tf exactly — AWS Backup calls KMS through several services; a wrong ViaService
# list would silently break backups. It is the ONLY allowed exception and is printed on every run.
dk_docs=$(for f in $(tf_files); do hcl_strip "$f"; done | awk '
  /^resource "aws_kms_key" "data"/ || /^resource "aws_kms_key_policy" "/ { inb=1; d=0; txt="" }
  inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m; txt=txt "\n" $0
        if (d<=0 && (n>0||m>0)) { inb=0
          # every aws_kms_key_policy counts (its key_id could be an alias of the data key)
          while (match(txt, /data[.]aws_iam_policy_document[.][A-Za-z0-9_-]+/)) {
            print substr(txt, RSTART+29, RLENGTH-29); txt=substr(txt, RSTART+RLENGTH) } } }' | sort -u | tr '\n' ' ')
# Review B3: a key-policy document can pull in other documents (source_policy_documents /
# override_policy_documents / any other data.aws_iam_policy_document.<y> reference inside it). Their statements
# are key-policy statements too: close dk_docs over every such reference (edge "<doc> <referenced doc>").
dk_edges=$(for f in $(tf_files); do hcl_strip "$f"; done | awk '
  /^data "aws_iam_policy_document" "/ { doc=$0; sub(/^data "aws_iam_policy_document" "/, "", doc); sub(/".*/, "", doc); ind=1; d=0 }
  ind { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m; s=$0
        while (match(s, /data[.]aws_iam_policy_document[.][A-Za-z0-9_-]+/)) {
          print doc, substr(s, RSTART+29, RLENGTH-29); s=substr(s, RSTART+RLENGTH) }
        if (d<=0 && (n>0||m>0)) ind=0 }')
while :; do
  dk_add=$(awk -v s=" $dk_docs " 'index(s, " " $1 " ") && !index(s, " " $2 " ") { print $2 }' <<<"$dk_edges" | sort -u | tr '\n' ' ')
  [ -n "${dk_add// /}" ] || break
  dk_docs="$dk_docs $dk_add"
done
for f in $(tf_files); do
  hcl_strip "$f" | awk -v file="$f" -v exc="$root/monitoring/backup.tf" -v dkdocs=" $dk_docs " '
    function strs(s, arr,   k) { k=0; while (match(s, /"[^"]*"/)) { arr[++k]=substr(s,RSTART+1,RLENGTH-2); s=substr(s,RSTART+RLENGTH) } return k }
    function actions(s,   a, k, i, x, p, rest) {
      rest=s; gsub(/"[^"]*"/, "", rest); sub(/^[[:space:]]*[a-z_]+[[:space:]]*=/, "", rest); gsub(/[][,[:space:]]/, "", rest)
      if (rest != "") dec=1                       # not a literal list: cannot prove it does not decrypt
      k=strs(s, a)
      for (i=1; i<=k; i++) { x=tolower(a[i])
        if (x !~ /^[a-z0-9:*?_-]+$/) { dec=1; continue }
        p=x; gsub(/[*]/, ".*", p); gsub(/[?]/, ".", p)
        if ("kms:decrypt" ~ ("^" p "$") || "kms:reencryptfrom" ~ ("^" p "$")) dec=1   # T-0078: ReEncryptFrom = Decrypt
        if ("kms:creategrant" ~ ("^" p "$")) cg=1 } }                                  # T-0078 orch item 1
    # T-0078: a condition that limits kms:CreateGrant to grants that cannot reveal plaintext
    function grantlimit(   v, k, i, a, rest, x) {
      v=tolower(cvar)
      if (v ~ /"kms:grantisforawsresource"/) return (ctest ~ /=[[:space:]]*"Bool"[[:space:]]*$/ && tolower(cval) ~ /^[[:space:]]*values[[:space:]]*=[[:space:]]*[[][[:space:]]*"true"[[:space:]]*,?[[:space:]]*[]][[:space:]]*$/)
      if (v !~ /"kms:grantoperations"/ || ctest !~ /=[[:space:]]*"ForAllValues:StringEquals"[[:space:]]*$/) return 0
      rest=cval; sub(/^[[:space:]]*values[[:space:]]*=/, "", rest); gsub(/"[^"]*"/, "", rest); gsub(/[][,[:space:]]/, "", rest)
      if (rest != "") return 0                    # not a literal list
      k=strs(cval, a); if (k == 0) return 0
      for (i=1; i<=k; i++) { x=tolower(a[i])
        if (x !~ /^[a-z]+$/ || x == "decrypt" || x == "reencryptfrom") return 0 }
      return 1 }
    function finish(   r) {
      if (deny || (!dec && !cg) || via) return
      if (!dec && glim) return                    # only CreateGrant, limited to non-decrypt grants / AWS resources
      if (sid == "BackupServiceDataKey" && file == exc && !prin) {
        print "NOTE G10: " file ":" start ": exception BackupServiceDataKey (AWS Backup role, follow-up open)"; return }
      if (prin) {
        if (index(dkdocs, " " doc " ") && !(proot && !pother)) {
          print "FAIL G10: " file ":" start ": data-key policy lets a non-root principal decrypt (kms:Decrypt / ReEncryptFrom / unlimited CreateGrant) without kms:ViaService"; bad=1 }
        return }
      r=res
      if (r !~ /aws_kms_key[.]data([.]|[[])/ && r ~ /^[[:space:]]*resources[[:space:]]*=/) {   # incl. data[0] (QA N4)
        sub(/^[[:space:]]*resources[[:space:]]*=/, "", r)
        gsub(/aws_kms_key[.][A-Za-z0-9_-]+([[][^]]*[]])?[.]arn/, "", r); gsub(/[][,[:space:]]/, "", r)
        if (r == "") return }
      if (dec) print "FAIL G10: " file ":" start ": kms:Decrypt / kms:ReEncryptFrom without kms:ViaService (identity policy; only a named non-data key aws_kms_key.<x>.arn is exempt)"
      else print "FAIL G10: " file ":" start ": kms:CreateGrant without kms:ViaService, a kms:GrantOperations limit (ForAllValues:StringEquals, no Decrypt / ReEncryptFrom) or kms:GrantIsForAWSResource = true (identity policy)"
      bad=1 }
    /^data "aws_iam_policy_document" "/ { doc=$0; sub(/^data "aws_iam_policy_document" "/, "", doc); sub(/".*/, "", doc) }
    /(^|[^A-Za-z_])statement[[:space:]]*[{]/ || /content[[:space:]]*[{]/ {
      if (!inst) { inst=1; depth=0; dec=0; cg=0; glim=0; via=0; deny=0; prin=0; proot=0; pother=0; sid=""; res=""; start=NR; mode=""; sub_d=0 } }
    inst {
      line=$0; n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); before=depth; depth+=n-m
      # continuation of a multi-line actions / resources / identifiers / condition values list
      if (mode != "") {
        if (mode=="act") actions(line); else if (mode=="res") res=res " " line; else if (mode=="ids") ids=ids " " line; else if (mode=="cval") cval=cval " " line
        bal+=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal<=0) mode=""
      } else if (line ~ /^[[:space:]]*(not_)?actions[[:space:]]*=/) {
        if (line ~ /not_actions/) dec=1; actions(line)
        bal=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal>0) mode="act"
      } else if (line ~ /^[[:space:]]*(not_)?resources[[:space:]]*=/) {
        res=line; bal=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal>0) mode="res"
      } else if (line ~ /^[[:space:]]*effect[[:space:]]*=[[:space:]]*"Deny"/) deny=1
      else if (match(line, /^[[:space:]]*sid[[:space:]]*=[[:space:]]*"[^"]*"/)) { s=substr(line,RSTART,RLENGTH); sub(/^[^"]*"/,"",s); sub(/"$/,"",s); sid=s }
      else if (line ~ /^[[:space:]]*(not_)?principals[[:space:]]*[{]/) { prin=1; inp=1; pd=depth; ids=""; notp=(line ~ /not_principals/) }
      else if (line ~ /^[[:space:]]*condition[[:space:]]*[{]/) { inc=1; cd=depth; ctest=""; cvar=""; cval="" }
      else if (inp && line ~ /^[[:space:]]*identifiers[[:space:]]*=/) { ids=line; bal=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal>0) mode="ids" }
      else if (inc && line ~ /^[[:space:]]*test[[:space:]]*=/) ctest=line
      else if (inc && line ~ /^[[:space:]]*variable[[:space:]]*=/) cvar=line
      else if (inc && line ~ /^[[:space:]]*values[[:space:]]*=/) { cval=line; bal=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal>0) mode="cval" }
      if (inp && mode=="" && depth<pd) { inp=0
        r=ids; sub(/^[[:space:]]*identifiers[[:space:]]*=/, "", r); k=strs(r, a); rest=r; gsub(/"[^"]*"/, "", rest); gsub(/[][,[:space:]]/, "", rest)
        if (rest != "" || k == 0 || notp) pother=1   # not_principals = everyone else: never exempt (QA N1)
        # only THIS account root counts as root: the account id from caller identity / the env variable (QA N2)
        for (i=1; i<=k; i++) { if (a[i] ~ /^arn:(aws|[$][{]local[.]partition[}]|[$][{]data[.]aws_partition[.][A-Za-z0-9_]+[.]partition[}]):iam::[$][{](local[.]account_id|var[.]aws_account_id|data[.]aws_caller_identity[.][A-Za-z0-9_]+[.]account_id)[}]:root$/) proot=1; else pother=1 } }
      if (inc && depth<cd) { inc=0
        if (tolower(cvar) ~ /"kms:viaservice"/ && ctest ~ /=[[:space:]]*"String(Equals|Like)"[[:space:]]*$/ && cval ~ /"/ && cval !~ /[*]/) via=1
        if (grantlimit()) glim=1 }
      if (depth<=0 && (n>0||m>0)) { finish(); inst=0 } }
    END { exit bad }' || fail=1
  # (c) IAM policy text only from aws_iam_policy_document
  hcl_strip "$f" | awk -v file="$f" '
    /^resource "/ { rtype=$0; sub(/^resource "/, "", rtype); sub(/".*/, "", rtype) }
    /^(data|module|output|locals|variable|provider|terraform)[[:space:]{"]/ { rtype="" }
    acc { val=val " " $0; bal+=gsub(/[[(]/,"&")-gsub(/[])]/,"&"); if (bal<=0) { acc=0; check() } next }
    /^[[:space:]]*(policy|assume_role_policy|inline_policy|policy_document|access_policies|source_policy_documents|override_policy_documents|source_json|override_json)[[:space:]]*=/ {
      if (rtype == "aws_ecr_lifecycle_policy") next
      val=$0; sub(/^[^=]*=/, "", val); start=NR; bal=gsub(/[[(]/,"&",val)-gsub(/[])]/,"&",val)
      if (bal>0) { acc=1; next } check() }
    function check(   r) {
      r=val; gsub(/data[.]aws_iam_policy_document[.][A-Za-z0-9_-]+([[][^]]*[]])?[.]json/, "", r); gsub(/[][,[:space:]]/, "", r)
      if (r != "") { print "FAIL G10: " file ":" start ": IAM policy text must come only from data.aws_iam_policy_document.<x>.json (no jsonencode / heredoc / file / string / variable)"; bad=1 } }
    END { exit bad }' || fail=1
  # (d) KMS grants cannot carry kms:ViaService. T-0078: ReEncryptFrom counts as Decrypt (ReEncryptTo alone does
  #     not); the operations value must be a literal list of plain names (multi-line lists are read to the end).
  hcl_strip "$f" | awk -v file="$f" '
    function ops(s,   rest) {
      rest=s; gsub(/"[^"]*"/, "", rest); sub(/^[[:space:]]*operations[[:space:]]*=/, "", rest); gsub(/[][,[:space:]]/, "", rest)
      if (rest != "") dec=1 }                     # not a literal list: cannot prove it does not decrypt
    /^resource "aws_kms_grant" "/ { inb=1; d=0; dec=0; om=0; start=NR }
    inb { line=$0; n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m
          if (tolower(line) ~ /"(decrypt|reencryptfrom)"/) dec=1
          if (om) { ov=ov " " line; ob+=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (ob<=0) { om=0; ops(ov) } }
          else if (line ~ /^[[:space:]]*operations[[:space:]]*=/) { ov=line; ob=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (ob>0) om=1; else ops(ov) }
          if (d<=0 && (n>0||m>0)) { if (om) dec=1
            if (dec) { print "FAIL G10: " file ":" start ": aws_kms_grant allows Decrypt / ReEncryptFrom (a grant has no kms:ViaService; use an IAM statement with the condition)"; bad=1 } inb=0 } }
    END { exit bad }' || fail=1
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
  hcl_strip "$bs" | awk '
       /resource "aws_ecs_task_definition" "bootstrap_migrate"/ { inb=1; d=0 }
       inb { n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); d+=n-m; if ($0 ~ /task_role_arn[[:space:]]*=/) found=1; if (d<=0 && (n>0||m>0)) inb=0 }
       END { exit found ? 1 : 0 }' \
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
  hcl_strip "$f" | awk -v file="$f" -v deploy="$([ "${f##*/}" = deploy_role.tf ] && echo 1 || echo 0)" \
      -v boot="$([ "${f##*/}" = bootstrap.tf ] && echo 1 || echo 0)" '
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
    END { exit bad }' || fail=1
done
# T-0067: the deploy role's Step Functions actions are an allow-list: states:StartExecution (only on
# aws_sfn_state_machine.bootstrap_migrate[0].arn), DescribeExecution, DescribeStateMachine (same list as the
# PR #107 G11-A check above; this one also reads case-insensitively and catches service wildcards). Any other action
# (UpdateStateMachine would let it change what runs with the master secret), any wildcard that reaches the states
# service ("*", "states:*", "states:Start*", "st*:*" …, case-insensitive), not_actions or a non-literal action
# list fails. Read on the comment-free text.
if [ -f "$root/modules/platform/deploy_role.tf" ]; then
  hcl_strip "$root/modules/platform/deploy_role.tf" | awk -v file="$root/modules/platform/deploy_role.tf" '
    function strs(s, arr,   k) { k=0; while (match(s, /"[^"]*"/)) { arr[++k]=substr(s,RSTART+1,RLENGTH-2); s=substr(s,RSTART+RLENGTH) } return k }
    function addact(s,   rest, a, k, i) {
      rest=s; gsub(/"[^"]*"/, "", rest); sub(/^[[:space:]]*[a-z_]+[[:space:]]*=/, "", rest); gsub(/[][,[:space:]]/, "", rest)
      if (rest != "") nonlit=1
      k=strs(s, a); for (i=1; i<=k; i++) acts[++na]=tolower(a[i]) }
    function glob(p) { gsub(/[*]/, ".*", p); gsub(/[?]/, ".", p); return "^" p "$" }
    function finish(   i, x, svc, act, okres) {
      okres = (res ~ /^[[:space:]]*resources[[:space:]]*=[[:space:]]*[[]aws_sfn_state_machine[.]bootstrap_migrate[[]0[]][.]arn[]][[:space:]]*$/)
      if (notact) { print "FAIL G11: " file ":" start ": deploy role must not use not_actions (it would include states:*)"; bad=1 }
      if (nonlit) { print "FAIL G11: " file ":" start ": deploy role actions must be a literal list (states:* allow-list)"; bad=1 }
      for (i=1; i<=na; i++) { x=acts[i]
        if (x !~ /^[a-z0-9*?-]+:[a-z0-9*?-]+$/) { if (x ~ /^[*?]+$/) { print "FAIL G11: " file ":" start ": deploy role action \"" x "\" includes every states action"; bad=1 } else { print "FAIL G11: " file ":" start ": deploy role action \"" x "\" is not service:action"; bad=1 } continue }
        svc=x; sub(/:.*/, "", svc); act=x; sub(/^[^:]*:/, "", act)
        if ("states" !~ glob(svc)) continue
        if (act == "startexecution") { if (!okres) { print "FAIL G11: " file ":" start ": states:StartExecution only on aws_sfn_state_machine.bootstrap_migrate[0].arn"; bad=1 } }
        else if (act != "describeexecution" && act != "describestatemachine") { print "FAIL G11: " file ":" start ": deploy role may only states:StartExecution / DescribeExecution / DescribeStateMachine (not \"" x "\")"; bad=1 } } }
    /(^|[^A-Za-z_])statement[[:space:]]*[{]/ || /content[[:space:]]*[{]/ {
      if (!inst) { inst=1; depth=0; na=0; nonlit=0; notact=0; res=""; mode=""; start=NR; split("", acts) } }
    inst {
      line=$0; n=gsub(/[{]/,"{"); m=gsub(/[}]/,"}"); depth+=n-m
      if (mode == "act") { addact(line); bal+=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal<=0) mode="" }
      else if (mode == "res") { res=res " " line; bal+=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal<=0) mode="" }
      else if (line ~ /^[[:space:]]*(not_)?actions[[:space:]]*=/) {
        if (line ~ /not_actions/) notact=1; addact(line); bal=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal>0) mode="act" }
      else if (line ~ /^[[:space:]]*(not_)?resources[[:space:]]*=/) {
        res=line; bal=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (bal>0) mode="res" }
      if (depth<=0 && (n>0||m>0)) { finish(); inst=0 } }
    END { exit bad }' || fail=1
fi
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
  hcl_strip "$f" | awk -v file="$f" -v mig="$mig" -v boot="$([ "${f##*/}" = bootstrap.tf ] && echo 1 || echo 0)" '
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
    END { exit bad }' || fail=1
  # Container definitions: only bootstrap.tf may map the migrator URL into a container.
  if [ "${f##*/}" != bootstrap.tf ]; then
    hits=$(grep -nE '^[^#]*valueFrom[^#]*('"$mig"')' "$f" || true)
    [ -z "$hits" ] || bad G13 "a container outside bootstrap.tf gets the migrator URL:
$f: $hits"
  fi
done
ecs="$root/modules/platform/ecs.tf"
if [ -f "$ecs" ]; then
  hcl_strip "$ecs" | awk '/resource "aws_iam_role" "execution"/ { inb=1; d=0 }
       inb { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); d+=n-c; if ($0 ~ /for_each[[:space:]]*=/) fe=1; if (d<=0 && (n>0||c>0)) inb=0 }
       END { exit fe ? 0 : 1 }' \
    || bad G13 "ecs.tf: aws_iam_role.execution must be one role per service (for_each), not one shared role"
  grep -Eq 'execution_role_arn[[:space:]]*=[[:space:]]*aws_iam_role\.execution\[each\.key\]\.arn' "$ecs" \
    || bad G13 "ecs.tf: each service task definition must use its own execution role (aws_iam_role.execution[each.key])"
  grep -Eq 'sid[[:space:]]*=[[:space:]]*"NeverTheMigratorUrl"' "$ecs" \
    || bad G13 "ecs.tf: service execution roles must carry the explicit Deny NeverTheMigratorUrl"
fi
dr="$root/modules/platform/deploy_role.tf"
if [ -f "$dr" ]; then
  hcl_strip "$dr" | awk '
       /statement[[:space:]]*\{/ { if (!inst) { inst=1; d=0; pass=0; ok=0; loose=0; start=NR } }
       inst { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); d+=n-c;
              if ($0 ~ /"iam:PassRole"|"iam:\*"/) pass=1;
              if ($0 ~ /local\.deploy_services/) ok=1;
              if ($0 ~ /for[[:space:]]+[a-z_]+(,[[:space:]]*[a-z_]+)?[[:space:]]+in[[:space:]]+aws_iam_role\.|values\(aws_iam_role\.|aws_iam_role\.[a-z_]+\[\*\]|role\/\*|resources[[:space:]]*=[[:space:]]*\["\*"\]/) loose=1;
              if (d<=0 && (n>0||c>0)) {
                if (pass && (!ok || loose)) { print "FAIL G13: deploy_role.tf:" start ": iam:PassRole must list only local.deploy_services roles (no loop over every role, no wildcard)"; bad=1 }
                inst=0 } }
       END { exit bad }' || fail=1
fi
bg="$production/break_glass.tf"
if [ -d "$production" ]; then
  grep -Eq 'resource "aws_cloudwatch_event_rule" "migrator_url_read"' "$bg" 2>/dev/null \
    || bad G13 "production must alert on reads of the migrator URL (rule migrator_url_read)"
  grep -Eq '=[[:space:]]*aws_cloudwatch_event_rule\.migrator_url_read\.name' "$bg" 2>/dev/null \
    || bad G13 "production rule migrator_url_read has no alert target"
fi
# T-0071 (security #91 N1): the role-passwords secret gets the same explicit Deny on every service execution role.
if [ -f "$ecs" ]; then
  hcl_strip "$ecs" | awk '/statement[[:space:]]*\{/ { inst=1; d=0; sid=0; deny=0; res=0 }
       inst { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); d+=n-c;
              if ($0 ~ /sid[[:space:]]*=[[:space:]]*"NeverTheRolePasswords"/) sid=1
              if ($0 ~ /effect[[:space:]]*=[[:space:]]*"Deny"/) deny=1
              if ($0 ~ /resources[[:space:]]*=[[:space:]]*\[aws_secretsmanager_secret\.db_role_passwords\.arn\]/) res=1
              if (d<=0 && (n>0||c>0)) { if (sid && deny && res) ok=1; inst=0 } }
       END { exit ok ? 0 : 1 }' \
    || bad G13 "ecs.tf: service execution roles must carry the explicit Deny NeverTheRolePasswords on aws_secretsmanager_secret.db_role_passwords"
fi
# G13 (h), T-0071 (security #91 N2, claude-qa 91-m1): the checks above read the literal secret name, so an Allow
# that reaches a bootstrap-only secret through an indirection (a local, a variable key, a whole-map reference, a
# module output) passed. Positive form instead: outside bootstrap.tf a bootstrap-only secret — literal name,
# resource or secret-version reference, module output, or a wildcard secret ARN that covers it — may appear ONLY
# (1) inside a Deny statement, (2) as the top-level `value =` line of an `output` block in an outputs.tf, (3) as the
# key line in modules/platform/secrets.tf, (4) as a *_secret_name line of the production event_pattern_vars; and
# every aws_secretsmanager_secret.app reference outside bootstrap.tf uses a literal key or exactly
# [local.service_db_secret[each.key]] (the map the tftests pin).
# T-0086 (security follow-up F1): any secret-version reference counts; the outputs.tf exemption holds only inside an
# output block; module.platform outputs are resolved from modules/platform/outputs.tf (every output whose value
# reaches such a secret, on top of the fixed names) instead of a fixed list; a secret ARN with an IAM wildcard
# (* or ?) is tested against the two bootstrap-only names.
# T-0087 (security N1 on #155): also any wildcard ARN that covers a bootstrap-only secret without spelling
# `secret:` (wildcard resource / resource-type / service segment), and, inside an Allow statement of a policy
# document, a secret-value read on every resource (resources = ["*"], not_resources, not_actions).
# Residual: a name assembled from fragments (format/join), a fully variable ARN, and "*" resources in a jsonencode
# policy are not seen here — the IAM Deny statements and the production alert are the controls for that.
g13h_fns='
    function hit(s,   t) {
      if (s ~ bsec) return 1
      if (arnhit(s)) return 1
      t = s
      gsub(/aws_secretsmanager_secret\.app\[local\.service_db_secret\[each\.key\]\]/, "", t)
      gsub(/aws_secretsmanager_secret\.app\["[^"]*"\]/, "", t)
      return (t ~ /aws_secretsmanager_secret\.app([^_A-Za-z0-9]|$)/)
    }
    function arnhit(s,   t, p) { # a secret ARN literal whose wildcard covers a bootstrap-only secret name
      t = s
      while (match(t, /secret:[^"]*/)) {
        p = substr(t, RSTART + 7, RLENGTH - 7); t = substr(t, RSTART + RLENGTH)
        if (p !~ /[*?]/) continue
        if (p !~ /\//) return 1        # secret:* / secret:dxhr-* — IAM * also matches "/", so it covers every path
        sub(/^[^\/]*\//, "*/", p)      # the name prefix (any env, literal or ${...}) is not what we test
        gsub(/[$][{][^}]*[}]/, "@", p); gsub(/[.]/, "[.]", p); gsub(/[+]/, "[+]", p)
        gsub(/[?]/, "#", p); gsub(/[*@]/, "~", p); gsub(/~/, ".*", p); gsub(/#/, ".", p)
        if ("n/db/role-passwords-AbC123" ~ ("^" p "$") || "n/app/migrator-database-url-AbC123" ~ ("^" p "$")) return 1
      }
      # T-0087: a wildcard ARN that never spells `secret:` (a wildcard resource or resource-type segment, or a
      # wildcard service). Partition, region and account are not what we test; the rest is matched as an IAM glob
      # against the two bootstrap-only secret ARNs.
      t = s
      while (match(t, /"arn:[^"]*"/)) {
        p = substr(t, RSTART + 1, RLENGTH - 2); t = substr(t, RSTART + RLENGTH)
        if (p !~ /[*?]/ || p ~ /secret:/) continue
        if (globcov(p, "arn:aws:secretsmanager:r:0:secret:n/db/role-passwords-AbC123") \
         || globcov(p, "arn:aws:secretsmanager:r:0:secret:n/app/migrator-database-url-AbC123")) return 1
      }
      return 0
    }
    function globre(p,   r, i, ch) { # IAM glob -> anchored ERE (* any run, ? one char, everything else literal)
      r = ""
      for (i = 1; i <= length(p); i++) {
        ch = substr(p, i, 1)
        if (ch == "*") { r = r ".*" }
        else if (ch == "?") { r = r "." }
        else if (ch ~ /[A-Za-z0-9_\/:@-]/) { r = r ch }
        else if (ch == "\\" || ch == "^" || ch == "]") { r = r "\\" ch }
        else { r = r "[" ch "]" }
      }
      return "^" r "$"
    }
    function globcov(p, target,   f, n, i, q) { # does ARN glob p (interpolations = *) cover target?
      gsub(/[$][{][^}]*[}]/, "*", p)
      n = split(p, f, ":")
      if (n >= 6) { q = "arn:*:" f[3] ":*:*"; for (i = 6; i <= n; i++) q = q ":" f[i]; p = q }
      return (target ~ globre(p))
    }
    function secread(a) { # an IAM action string (glob, any case) that covers a secret-value read
      a = tolower(a)
      return ("secretsmanager:getsecretvalue" ~ globre(a) || "secretsmanager:batchgetsecretvalue" ~ globre(a))
    }'
# every aws_secretsmanager_secret_version lives in bootstrap.tf (they carry the bootstrap-only values), so any
# reference to one elsewhere counts — its .arn / .secret_id is the secret's ARN.
bsec_base='app/migrator-database-url|aws_secretsmanager_secret\.db_role_passwords|aws_secretsmanager_secret_version\.|/db/role-passwords'
mod_outs='app_secret_arns|db_role_passwords_secret_[a-z_]+|migrator_url_secret_name'
if [ -f "$root/modules/platform/outputs.tf" ]; then
  extra=$(hcl_strip "$root/modules/platform/outputs.tf" | BSEC="$bsec_base" awk 'BEGIN { bsec = ENVIRON["BSEC"] }'"$g13h_fns"'
    /^output "[^"]*"/ { split($0, q, "\""); name = q[2]; d = 0; ino = 1 }
    ino { d += gsub(/[{]/, "{") - gsub(/[}]/, "}"); if (hit($0)) print name; if (d <= 0) ino = 0 }' | sort -u | paste -sd'|' -)
  [ -z "$extra" ] || mod_outs="$mod_outs|$extra"
fi
bsec="$bsec_base|module\\.platform\\.($mod_outs)([^_A-Za-z0-9]|\$)"
for f in $(tf_files); do
  [ "${f##*/}" = bootstrap.tf ] && continue
  rel="${f#"$root"/}"
  hcl_strip "$f" | BSEC="$bsec" awk -v file="$f" -v rel="$rel" '
    BEGIN { bsec = ENVIRON["BSEC"] } # ENVIRON: -v would eat the regex backslashes
    '"$g13h_fns"'
    # output-block tracking for the outputs.tf exemption: ino = inside `output "x" { }`, odb = depth before the line
    { odb = od; ino = outb
      if (!outb && $0 ~ /^output "[^"]*"[ \t]*[{]/) { outb = 1; ino = 1; od = 0; odb = 0 }
      if (outb) { od += gsub(/[{]/, "{") - gsub(/[}]/, "}"); if (od <= 0) outb = 0 } }
    function allowed(s, base) {
      base = file; sub(/.*\//, "", base)
      if (base == "outputs.tf" && ino && odb == 1 && s ~ /^[ \t]*value[ \t]*=/) return 1
      if (rel == "modules/platform/secrets.tf" && s ~ /^[ \t]*"app\/migrator-database-url"[ \t]*=[ \t]*"/) return 1
      if (rel == "envs/production/break_glass.tf" && s ~ /^[ \t]*(migrator_url|role_passwords)_secret_name[ \t]*=[ \t]*module\.platform\.(migrator_url_secret_name|db_role_passwords_secret_name)[ \t]*$/) return 1
      return 0
    }
    /statement[[:space:]]*\{/ || /content[[:space:]]*\{/ { if (!inst) { inst=1; depth=0; deny=0; h=0; rd=0; rall=0; cur=""; start=NR } }
    inst { n=gsub(/[{]/,"{"); c=gsub(/[}]/,"}"); depth+=n-c
           if ($0 ~ /effect[[:space:]]*=[[:space:]]*"Deny"/) deny=1
           if (hit($0)) h=1
           # T-0087: a secret-value read on every resource (resources = ["*"], or not_resources / not_actions in an
           # Allow) covers the bootstrap-only secrets without naming them. cur = the list the line belongs to.
           if ($0 ~ /^[ \t]*[A-Za-z_]+[ \t]*=/ || n > 0) { cur = ""
             if ($0 ~ /^[ \t]*actions[ \t]*=/) cur = "a"; else if ($0 ~ /^[ \t]*resources[ \t]*=/) cur = "r"
             if ($0 ~ /^[ \t]*not_actions[ \t]*=/) rd = 1
             if ($0 ~ /^[ \t]*not_resources[ \t]*=/) rall = 1 }
           q = $0
           while (match(q, /"[^"]*"/)) {
             v = substr(q, RSTART + 1, RLENGTH - 2); q = substr(q, RSTART + RLENGTH)
             if (cur == "a" && secread(v)) rd = 1
             if (cur == "r" && v == "*") rall = 1 }
           if (depth<=0 && (n>0||c>0)) {
             if (h && !deny) { print "FAIL G13: " file ":" start ": Allow statement reaches a bootstrap-only secret or an indirect app/* secret reference (G13 h)"; bad=1 }
             if (rd && rall && !deny) { print "FAIL G13: " file ":" start ": Allow statement reads secret values on every resource (covers the bootstrap-only secrets, G13 h)"; bad=1 }
             inst=0 }
           next }
    hit($0) && !allowed($0) { print "FAIL G13: " file ":" NR ": bootstrap-only secret / indirect app/* secret reference outside a Deny statement (G13 h): " $0; bad=1 }
    END { exit bad }' || fail=1
done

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

# --- G15 --- IAM attachments (T-0077, issue 2026-12-10_2350 items 1 + 4). Read on the comment-free text.
# (a) The deploy role gets permissions ONLY from modules/platform/deploy_role.tf (the file the G11 allow-list
#     reads) and never from a managed policy:
#     - aws_iam_role.deploy is referenced only in deploy_role.tf, and as `value = aws_iam_role.deploy.arn` in
#       modules/platform/outputs.tf;
#     - the module output deploy_role_arn is only re-exported (`value = module.<x>.deploy_role_arn`), never used
#       by a resource or local (an ARN can be split back into the role name and attached to);
#     - no string outside deploy_role.tf names the role (…github-deploy);
#     - deploy_role.tf has no aws_iam_role_policy_attachment / aws_iam_policy_attachment /
#       aws_iam_role_policy_attachments_exclusive resource and no managed_policy_arns;
#     - positive form (fail-closed, PR #132 B1): in aws_iam_role_policy, aws_iam_role_policy_attachment,
#       aws_iam_role_policy_attachments_exclusive, aws_iam_role_policies_exclusive, aws_iam_policy_attachment and
#       aws_iam_instance_profile the role / role_name / roles value is only literal aws_iam_role.<x>[…].name|id
#       references (a list of them is fine). A string, function, interpolation, variable, local or data lookup
#       fails, and no data "aws_iam_role" exists anywhere — so the deploy role cannot be targeted by a computed name.
# (b) AWS managed policies (arn:<partition>:iam::aws:policy/…) only from the allow-list below, as literal ARNs
#     (<partition> = aws, ${local.partition} or ${data.aws_partition.<x>.partition}; no other interpolation).
#     Every policy_arn / policy_arns / managed_policy_arns value is only such literals, aws_iam_policy.<x>.arn
#     (its document goes through G10), or local.<x>_managed_policy_arns[each.value | each.key], and every local
#     named *_managed_policy_arns is a map written one `key = "<allow-listed ARN>"` entry per line. A
#     data "aws_iam_policy" lookup, a variable, a customer-managed ARN string or a computed name fails.
#     Adding a policy to the allow-list is a reviewed change to this file (claude-security).
g15_allow='service-role/AmazonECSTaskExecutionRolePolicy|service-role/AWSBackupServiceRolePolicyForBackup|service-role/AWSBackupServiceRolePolicyForRestores|AWSBackupServiceRolePolicyForS3Backup|AWSBackupServiceRolePolicyForS3Restore'
for f in $(tf_files); do
  hcl_strip "$f" | awk -v file="$f" -v allow="$g15_allow" \
      -v isdep="$([ "$f" = "$root/modules/platform/deploy_role.tf" ] && echo 1 || echo 0)" \
      -v isout="$([ "$f" = "$root/modules/platform/outputs.tf" ] && echo 1 || echo 0)" '
    function strs(s, arr,   k) { k=0; while (match(s, /"[^"]*"/)) { arr[++k]=substr(s,RSTART+1,RLENGTH-2); s=substr(s,RSTART+RLENGTH) } return k }
    function no(msg) { print "FAIL G15: " file ":" NR ": " msg; bad=1 }
    function chkv(   r, s, ok) {   # value of a policy_arn / policy_arns / managed_policy_arns attribute
      r=val; ok=1
      while (match(r, /"[^"]*"/)) { s=substr(r, RSTART, RLENGTH); if (s !~ /:iam::aws:policy\//) ok=0; r=substr(r, 1, RSTART-1) " " substr(r, RSTART+RLENGTH) }
      gsub(/aws_iam_policy[.][A-Za-z0-9_-]+([[][^]]*[]])?[.]arn/, "", r)
      gsub(/local[.][A-Za-z0-9_]+_managed_policy_arns[[]each[.](value|key)[]]/, "", r)
      gsub(/[][,[:space:]]/, "", r)
      if (r != "" || !ok) { print "FAIL G15: " file ":" start ": managed policy attached by something other than an allow-listed AWS ARN literal, aws_iam_policy.<x>.arn or local.<x>_managed_policy_arns[each.value]"; bad=1 } }
    function chkr(   r) {   # value of a role / role_name / roles attribute of an IAM attachment resource
      r=rval
      gsub(/aws_iam_role[.][A-Za-z0-9_-]+([[][^]]*[]])?[.](name|id)([^A-Za-z0-9_.[]|$)/, " ", r)
      gsub(/[],[:space:]]/, "", r); sub(/^[[]/, "", r)
      if (r != "") { print "FAIL G15: " file ":" rstart ": IAM attachment role is not a literal aws_iam_role.<x>[…].name|id reference (computed role names are not allowed)"; bad=1 } }
    BEGIN { okarn = "^arn:(aws|[$][{]local[.]partition[}]|[$][{]data[.]aws_partition[.][A-Za-z0-9_]+[.]partition[}]):iam::aws:policy/(" allow ")$" }
    {
      line=$0
      if (/^(resource|data|module|output|locals|variable|provider|terraform)[[:space:]{"]/) rtype=""
      if (/^resource "/) { rtype=line; sub(/^resource "/, "", rtype); sub(/".*/, "", rtype)
        if (isdep && rtype ~ /^aws_iam_(role_policy_attachment|policy_attachment|role_policy_attachments_exclusive)$/) no("deploy_role.tf must not attach managed policies to the deploy role (" rtype ")") }
      # (a) the deploy role
      if (!isdep && line ~ /aws_iam_role[.]deploy([^A-Za-z0-9_-]|$)/ && !(isout && line ~ /^[[:space:]]*value[[:space:]]*=[[:space:]]*aws_iam_role[.]deploy[.]arn[[:space:]]*$/))
        no("aws_iam_role.deploy referenced outside deploy_role.tf (its permissions must all be in that file)")
      if (line ~ /[.]deploy_role_arn([^A-Za-z0-9_-]|$)/ && line !~ /^[[:space:]]*value[[:space:]]*=[[:space:]]*module[.][A-Za-z0-9_-]+[.]deploy_role_arn[[:space:]]*$/)
        no("deploy_role_arn used for anything but an output re-export")
      if (!isdep && tolower(line) ~ /"[^"]*github-deploy/) no("the deploy role named by a string outside deploy_role.tf")
      if (isdep && line ~ /^[[:space:]]*managed_policy_arns[[:space:]]*=/) no("the deploy role must not have managed_policy_arns")
      # (a) positive form: the role an IAM attachment targets is only a literal aws_iam_role.<x>[…].name|id
      #     reference (no string, function, interpolation, variable, local or data lookup can hide the deploy role)
      if (line ~ /^data "aws_iam_role"/) no("data \"aws_iam_role\" lookup (a role is referenced only as aws_iam_role.<x>)")
      if (racc) { rval=rval " " line; rbal+=gsub(/[[(]/,"&",line)-gsub(/[])]/,"&",line); if (rbal<=0) { racc=0; chkr() } next }
      if (rtype ~ /^aws_iam_(role_policy|role_policy_attachment|role_policy_attachments_exclusive|role_policies_exclusive|policy_attachment|instance_profile)$/ \
          && line ~ /^[[:space:]]*(role|role_name|roles)[[:space:]]*=/) {
        rval=line; sub(/^[^=]*=/, "", rval); rstart=NR; rbal=gsub(/[[(]/,"&",rval)-gsub(/[])]/,"&",rval)
        if (rbal>0) racc=1; else chkr() }
      # (b) every AWS managed policy ARN literal is on the allow-list
      k=strs(line, a)
      for (i=1; i<=k; i++) if (a[i] ~ /:iam::aws:policy\// && a[i] !~ okarn) no("AWS managed policy not on the G15 allow-list (or not a literal ARN): " a[i])
      # (b) *_managed_policy_arns maps: one literal entry per line
      if (inmap) { md+=gsub(/[{]/,"{",line)-gsub(/[}]/,"}",line)
        if (md<=0) inmap=0
        else if (line !~ /^[[:space:]]*$/ && line !~ /^[[:space:]]*"?[A-Za-z0-9_-]+"?[[:space:]]*=[[:space:]]*"[^"]*:iam::aws:policy\/[^"]*"[[:space:]]*,?[[:space:]]*$/)
          no("a *_managed_policy_arns map entry must be key = \"<allow-listed AWS managed policy ARN>\"")
        next }
      if (line ~ /^[[:space:]]*[A-Za-z0-9_]+_managed_policy_arns[[:space:]]*=/) {
        if (line ~ /=[[:space:]]*[{][[:space:]]*$/) { inmap=1; md=1; next }
        no("a *_managed_policy_arns local must be a map written one entry per line") }
      # (b) attachment values
      if (acc) { val=val " " line; bal+=gsub(/[[(]/,"&",line)-gsub(/[])]/,"&",line); if (bal<=0) { acc=0; chkv() } next }
      if (line ~ /^[[:space:]]*(policy_arn|policy_arns|managed_policy_arns)[[:space:]]*=/) {
        val=line; sub(/^[^=]*=/, "", val); start=NR; bal=gsub(/[[(]/,"&",val)-gsub(/[])]/,"&",val)
        if (bal>0) acc=1; else chkv() }
    }
    END { exit bad }' || fail=1
done
# (c) PR #132 B2: the role (a) protects really IS the deploy role. Positive existence + uniqueness:
#     - `resource "aws_iam_role" "deploy"` is declared exactly once in the tree, in modules/platform/deploy_role.tf,
#       and it is the only aws_iam_role in that file;
#     - GitHub OIDC trust (web identity) needs a Federated principal, and IAM policy text only comes from
#       aws_iam_policy_document (G10 (c)). So: every principals `type` in every policy document is a literal,
#       and "Federated" (any case) appears only in deploy_role.tf's data "aws_iam_policy_document" "deploy_assume";
#       a non-literal type (variable, dynamic content, function) fails. Read anywhere on the line, so a one-line
#       `principals { type = … }` block is seen too;
#     - deploy_assume is referenced exactly once, as the assume_role_policy of aws_iam_role.deploy (not merged
#       into another document, not the trust of another role);
#     - defence in depth: outside deploy_role.tf no text names the GitHub OIDC issuer / provider
#       (githubusercontent, openid_connect_provider, oidc-provider, WebIdentity; any case).
#     Together with (g) of G0 (no import / moved / removed), no other aws_iam_role can be or become the role
#     GitHub Actions assumes.
g15_dep="$root/modules/platform/deploy_role.tf"
g15_decl=$(for f in $(tf_files); do hcl_strip "$f" | awk -v file="$f" '/^resource "aws_iam_role" "deploy" [{]/ { print file ":" NR }'; done)
if [ "$(printf '%s\n' "$g15_decl" | grep -c .)" -ne 1 ] || [ "${g15_decl%:*}" != "$g15_dep" ]; then
  bad G15 "resource \"aws_iam_role\" \"deploy\" must be declared exactly once, in modules/platform/deploy_role.tf (found: ${g15_decl:-none})"
fi
if [ -f "$g15_dep" ]; then
  hits=$(hcl_strip "$g15_dep" | awk -v file="$g15_dep" '/^resource "aws_iam_role" "/ && !/^resource "aws_iam_role" "deploy" [{]/ { print file ":" NR ": " $0 }')
  [ -z "$hits" ] || bad G15 "deploy_role.tf may declare only the deploy role (aws_iam_role.deploy):
$hits"
fi
# deploy_assume (any module, so another file of the platform module cannot reuse it as a trust or merge it):
# referenced exactly once in the whole tree, and that once is the deploy role trust in deploy_role.tf.
hits=$(for f in $(tf_files); do hcl_strip "$f" | awk -v file="$f" -v isdep="$([ "$f" = "$g15_dep" ] && echo 1 || echo 0)" '
    /^(resource|data|module|output|locals|variable|provider|terraform|check)[[:space:]{"]/ { blk=$0 }
    /deploy_assume([^A-Za-z0-9_-]|$)/ && !/^data "aws_iam_policy_document" "deploy_assume" [{]/ {
      ok = isdep && blk ~ /^resource "aws_iam_role" "deploy" [{]/ && $0 ~ /^[[:space:]]*assume_role_policy[[:space:]]*=[[:space:]]*data[.]aws_iam_policy_document[.]deploy_assume[.]json[[:space:]]*$/
      print (ok ? "OK " : "BAD ") file ":" NR ": " $0 }'; done)
if [ "$(grep -c '^OK ' <<<"$hits")" -ne 1 ] || grep -q '^BAD ' <<<"$hits"; then
  bad G15 "the GitHub OIDC trust document deploy_assume must be referenced exactly once, as the assume_role_policy of aws_iam_role.deploy in deploy_role.tf:
${hits:-<no reference>}"
fi
for f in $(tf_files); do
  hcl_strip "$f" | awk -v file="$f" -v isdep="$([ "$f" = "$g15_dep" ] && echo 1 || echo 0)" '
    function no(msg) { print "FAIL G15: " file ":" NR ": " msg; bad=1 }
    /^(resource|data|module|output|locals|variable|provider|terraform|import|moved|removed|check)[[:space:]{"]/ { doc="" }
    /^data "aws_iam_policy_document" "/ { doc=$0; sub(/^data "aws_iam_policy_document" "/, "", doc); sub(/".*/, "", doc) }
    {
      line=$0
      if (!isdep && tolower(line) ~ /githubusercontent|openid_connect_provider|oidc-provider|webidentity/)
        no("GitHub OIDC issuer / provider / web identity named outside deploy_role.tf (only the deploy role may trust GitHub)")
      if (doc != "" && match(line, /(^|[^A-Za-z0-9_.])type[[:space:]]*=[[:space:]]*[^=]/)) {
        v=substr(line, RSTART+RLENGTH-1); sub(/^[[:space:]]+/, "", v)
        if (v !~ /^"[^"$%]*"/) no("principals type is not a literal string (cannot prove it is not Federated)")
        else { match(v, /^"[^"]*"/); t=tolower(substr(v, 2, RLENGTH-2))
          if (t == "federated" && !(isdep && doc == "deploy_assume"))
            no("Federated principal outside deploy_role.tf deploy_assume (only the deploy role may trust GitHub OIDC)") }
      }
      # an action (literal glob, any case) that covers sts:AssumeRoleWithWebIdentity: only in deploy_assume
      if (doc != "" && !(isdep && doc == "deploy_assume")) {
        if (inact) { acts=acts " " line; abal+=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (abal<=0) { inact=0; chka() } }
        else if (match(line, /(^|[^A-Za-z0-9_.])(not_)?actions[[:space:]]*=/)) {   # anywhere: one-line blocks too
          acts=substr(line, RSTART); astart=NR; notact=(acts ~ /not_actions/); line=acts
          abal=gsub(/[[]/,"[",line)-gsub(/[]]/,"]",line); if (abal>0) inact=1; else chka() }
      }
    }
    function chka(   r, a, k, i, p) {
      r=acts; sub(/^[^=]*=/, "", r); k=0
      while (match(r, /"[^"]*"/)) { a[++k]=tolower(substr(r, RSTART+1, RLENGTH-2)); r=substr(r, 1, RSTART-1) " " substr(r, RSTART+RLENGTH) }
      gsub(/[][,[:space:]]/, "", r)
      if (r != "") { print "FAIL G15: " file ":" astart ": policy actions are not a literal list (cannot prove they exclude sts:AssumeRoleWithWebIdentity)"; bad=1; return }
      if (notact) return   # not_actions in a trust: Federated is still needed (checked above)
      for (i=1; i<=k; i++) { p=a[i]
        if (p !~ /^[a-z0-9:*?_-]+$/) { print "FAIL G15: " file ":" astart ": action \"" a[i] "\" is not a plain service:action literal"; bad=1; continue }
        gsub(/[*]/, ".*", p); gsub(/[?]/, ".", p)
        if ("sts:assumerolewithwebidentity" ~ ("^" p "$")) { print "FAIL G15: " file ":" astart ": action " a[i] " covers sts:AssumeRoleWithWebIdentity outside deploy_role.tf deploy_assume"; bad=1 } } }
    END { exit bad }' || fail=1
done

# --- G16 --- (T-0082) no literal partition in an ARN: every ARN built in Terraform uses ${local.partition} or
# ${data.aws_partition.<x>.partition} (modules/platform, monitoring and the production root all define it), so the
# same code plans in any partition and one spelling is reviewed. Read on the comment-free text.
for f in $(tf_files); do
  hcl_strip "$f" | awk -v file="$f" '
    /arn:aws(-[a-z]+)*:/ { print "FAIL G16: " file ":" NR ": literal partition in an ARN (use arn:${local.partition}:…)"; bad=1 }
    END { exit bad }' || fail=1
done

if [ "$fail" -eq 0 ]; then say "guardrails: all checks passed ($root)"; fi
exit "$fail"
