# T-0062 — IaC guard hardening: G6/G10 text-check gaps + T-0047 review notes

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-security second review) |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0047 |
| Reviewer | claude-qa + claude-security (second owner, team/OWNERSHIP.md) |
| Branch | `task/T-0062-iac-guard-hardening` (built off main 61b70da, rebased clean on main dc3ce0f) |
| Locks | `infra/scripts/check-guardrails.sh`, `infra/scripts/test-guardrails.sh`, this card; round 2 adds `infra/modules/network/variables.tf` (one `nullable = false`, own zone) |
| Created | 2026-12-09 (claude-orch, from claude-qa (#59 review, detail in private repo) and claude-security's 5 non-blocking notes on #59) |

## Goal
Close the forms that still slip past the G6/G10 text checks, and handle the review notes.

## Acceptance criteria
- [x] Every form claude-qa lists in its private #59 report has a neutral seeded fixture that now fails
- [x] claude-security's 5 non-blocking notes on #59 are each fixed or answered in the card
- [x] No false positive on the current infra tree

## What changed (public-safe summary; the form list lives in the private reports)
- **Comment-free reading** (`hcl_strip`): G6 and G10 read each `.tf` with `#`, `//` and `/* … */` comments
  removed (strings, `${…}` and nested strings kept) and heredoc bodies blanked; line numbers stay true.
  Each file is stripped once per run (cache), fast path for lines without `#`, `/`, `<`.
- **G6**: the required attribute must be a DIRECT attribute of the block and the whole line:
  `storage_encrypted = true` and nothing else; `kms_key_id = <plain key reference>` (no `null`, `""`,
  conditional or function); SSE config `bucket = aws_s3_bucket.<b>.id|bucket` as a whole line.
- **G10 (a)** every identity statement (no principals, not Deny) that can decrypt — the action is matched as an
  IAM glob, case-insensitive, against `kms:Decrypt` (covers lower/upper case, `kms:De*`, `kms:*crypt`, `kms:*`,
  `*`), plus `not_actions` and non-literal action lists — needs a POSITIVE `kms:ViaService` condition
  (`StringEquals|StringLike`, literal values, no `*`). The only resources exempt are named non-data keys
  (`aws_kms_key.<x>.arn`, x ≠ data). So `"*"`, `…:key/*`, `not_resources`, locals, variables and module outputs
  all need the condition (the alias problem is solved by an allow-list, not by tracking aliases).
- **G10 (b)** key policy of the data key (doc of `aws_kms_key.data` and of every `aws_kms_key_policy`): a
  decrypt statement for any principal other than account root needs the condition.
- **G10 (c)** IAM policy text only from `data.aws_iam_policy_document.<x>[…].json` (`policy`,
  `assume_role_policy`, `inline_policy`, `policy_document`, `access_policies`, `source/override_policy_documents`,
  `source/override_json`); jsonencode / heredoc / file() / strings / variables fail.
  `aws_ecr_lifecycle_policy.policy` is not IAM → skipped.
- **G10 (d)** no `aws_kms_grant` with Decrypt (grants cannot carry ViaService).
- **G10 exception** `BackupServiceDataKey` only in `<infra>/monitoring/backup.tf` exactly (R5).
- Side fix: G9/G10 `cmd | grep -q` pipelines replaced by here-strings (shellcheck SC2337: with pipefail a SIGPIPE
  could skip a `&& bad` → fail-open on `log_statement all/mod`).

## claude-qa forms on #59 (P1–P6)
All six are covered by seeded fixtures in `test-guardrails.sh` (block "T-0062 G6" and "T-0062 G10");
P5 is answered by banning non-document policy text (option "ban" from the QA suggestion), not by parsing JSON.

## claude-security notes on #59 (R1–R5; R6 was an acceptance)
| Note | Answer |
|------|--------|
| R1 `//` and `/* */` comments satisfy G6 | fixed (`hcl_strip`), fixtures for trailing `#`, `//`, `/* */` in DB, log group and SSE |
| R2 `true` followed by an expression | fixed (whole-line match), fixtures `? :` and `&&` |
| R3 `kms_key_id = null` | fixed (plain reference only), fixtures `null` and conditional-with-null |
| R4 local alias, jsonencode, kms grant, `"*"` in identity policies | fixed by G10 (a)/(c)/(d); key policies use `*` = "this key" → handled by (b) for the data key |
| R5 exception path not anchored | fixed (`$root/monitoring/backup.tf` exactly), fixture in `modules/x/monitoring/backup.tf` |
| R6 backup exception itself | unchanged, still printed on every run (ViaService follow-up stays open) |

## Defaults decided (Owner: speed, record them)
- Allow-list instead of alias tracking for G10 resources: stricter and simpler; a new identity decrypt on
  another key must name `aws_kms_key.<x>.arn` in the same module or carry ViaService.
- Heredoc bodies are blanked for G6/G10 (fail-closed: a heredoc can never satisfy a requirement; a heredoc
  IAM policy is rejected by (c)).
- Scope stays G6/G10; G11/G13 keep their whole-line-comment handling (not in this card). (Round 2: every
  block-counting rule, G7/G8/G11/G13 included, now reads the stripped stream — needed for B1.)

## Residuals (not closed here, for orch to triage)
- AWS **managed** policies attached by ARN (`policy_arn`) are not inspected (a broad managed policy could
  include kms:*). Suggest an allow-list of attachable managed-policy ARNs (new card).
- ~~`kms_key_id = var.x` is accepted; whether that variable can be null is left to tftests~~ — closed in round 2
  (variable must be `nullable = false` without default).
- Still a text check: unusual-but-valid HCL (one-line blocks with attributes, multi-line condition values)
  fails closed rather than being parsed.

## Evidence
- `bash infra/scripts/test-guardrails.sh` in `bash:5.2` (BusyBox awk): **108 passed, 0 failed**; in
  `debian:stable-slim` (mawk): **108 passed, 0 failed**. CI job `iac` (ubuntu) runs the same on the PR.
- 29 new tests: 27 seeded `G6`/`G10` fixtures + 1 neutral (expect pass: comments next to real values, `#`/`//`
  inside strings, ViaService on `*`, decrypt on a named non-data key) + 1 multi-line actions regression.
  The same suite against main's `check-guardrails.sh`: **27 of the new fixtures PASS the old check** (each was a
  real gap); with this branch all fail with `FAIL G6:` / `FAIL G10:`.
- Real infra: `guardrails: all checks passed (infra)` (only the known `NOTE G10` backup exception).
- `shellcheck -S warning`: clean except pre-existing SC2044 (G7 `for … in $(find …)`).
- Nothing applied to AWS; no Terraform change.
- The local runs above were on the 61b70da base. After the rebase on dc3ce0f (main now has PR #107's G11-A
  states: allow-list and T-0069 deploy-role statements; no textual conflict), the re-run is CI job `iac` on the PR.

## Round 2 — claude-security CHANGES REQUESTED @ 20c4528 (B1–B3, N1) + overlapping claude-qa N1–N4
Detail of every form: private repo `ai-workspace/reports/security/2026-12-11_0030_PR114-115-detail.md` and
`ai-workspace/reports/reviews/2026-12-10_2330_claude-qa_PR114-PR115-detail.md`. Public summary:

| Item | Fix | Seeded fixtures (`test-guardrails.sh`, block "T-0062 round 2") |
|------|-----|------|
| B1 brackets inside string values moved the block depth | `hcl_strip` replaces every `{ } [ ] ( )` in the literal part of a string with `~` (interpolations keep their brackets, `$${` / `%%{` escapes handled). Every block-counting rule now reads the stripped stream: G6, G6-SSE, G7, G8, G10, G11 (bootstrap task + statement rules), G13 — not only G6/G10 | G6, G10 (a), G10 (b), G11 (dynamic `content {}` form) |
| B2 identifier block labels | `hcl_strip` rewrites `resource` / `data` / `module` / `variable` / `output` / `provider` / `dynamic` headers to the canonical quoted form, so every `^resource "<type>" "` rule sees them | G10 (d) grant, G10 (b) data key, G6 database |
| B3 documents merged into the key policy | the key-policy document set is closed transitively over every `data.aws_iam_policy_document.<y>` reference inside a document (fixed point) | two levels (source → override) |
| N1 (security) log-group key could be null | `kms_key_id` must be `aws_kms_key.<x>[…].arn` or `var.<x>`; the variable in the same directory needs `nullable = false` and no default (modules/network `logs_kms_key_arn` got `nullable = false`). Locals / module outputs / data values no longer accepted | local, nullable variable, variable with default |
| QA N1 `not_principals` treated as principals | `not_principals` is never "root only" | 1 |
| QA N2 any account's root counted as root | root = `arn:…:iam::${local.account_id \| var.aws_account_id \| data.aws_caller_identity.<x>.account_id}:root` only | 1 |
| QA N3 | = B3 | — |
| QA N4 indexed data key exempt | `aws_kms_key.data[…]` is the data key | 1 |

Plus one neutral fixture (expect pass): brackets and `$${…}` in strings, identifier labels on compliant blocks,
a ViaService statement with brackets in its sid.

Not robust as a text check (said plainly): the guard is still a line-oriented reading of HCL, not a parser.
The two remaining gaps of that kind are (1) values computed at plan time (a variable / local that holds
"kms:Decrypt" in an actions list is caught only as a "non-literal list"), and (2) policy JSON from AWS managed
policies. The robust answer is checking `terraform show -json` of a plan (rendered IAM JSON) in CI; that needs
a plan with credentials, so it belongs with the deploy pipeline — follow-up note to claude-orch, not this card.

Defaults decided: mask with `~` (not a control character: grep / here-strings stay text-safe, and `~` is not a
valid IAM action character, so a masked action still counts as "cannot prove it does not decrypt").
Canonicalise instead of FAIL on identifier labels (no false positive if someone writes them legitimately).

Deferred to follow-up (claude-orch): QA N5 (`kms:ReEncryptFrom` treated like Decrypt — a design call for
claude-security), managed-policy attachments (residual above).

## Round 3 — claude-security CHANGES REQUESTED @ 2a6d779 (R1, R2) + claude-qa N7 (= R1)
Detail of the forms: private repo `ai-workspace/reports/security/2026-12-11_0130_PR114-115-delta.md`. Fix = fail
closed, new gate **G0** in `check-guardrails.sh` (runs before every other rule):

| Item | Fix | Seeded fixtures (block "T-0062 round 3") |
|------|-----|------|
| R1 block headers `canon()` cannot parse were passed through, so no rule saw the block | after `canon()`, any line that starts with `resource` / `data` / `module` / `variable` / `output` / `provider` / `dynamic` followed by a quote or by whitespace and anything but `=` must be the canonical ASCII form `keyword "l1" ["l2"] {` (dynamic: any indent); read with `LC_ALL=C` so no letter class matches a non-ASCII byte. Anything else → `FAIL G0` | escaped type label (kms grant), escaped name label (data key), non-ASCII identifier label (kms grant) + 1 neutral (unspaced / identifier headers, keyword-led attributes and `data.…` list items) |
| R2 Terraform file forms never read (`tf_files` = `*.tf`) | `FAIL G0` on any `*.tf.json`, `override.tf`, `*_override.tf`, `*.tofu`, `*.tofu.json` under `infra/` (outside `.terraform/`) | `.tf.json` (kms grant), `bootstrap_override.tf` (task role), `override.tf` (deploy policy), `.tofu` |

Proof that the forms are real Terraform (security asked for `terraform validate` in CI): `test-guardrails.sh`
now runs 4 `terraform validate` proofs where terraform is installed (CI job `iac`), on the built-in
`terraform_data` resource (no provider download, no credentials): escaped / non-ASCII / unspaced labels validate
and the escaped names resolve (so they are decoded); a `.tf.json`, an `x_override.tf` and an `override.tf` file
with an undeclared reference make validate fail on that reference (so Terraform loads / merges them).

Defaults decided: FAIL (not canonicalise further) on anything `canon()` cannot parse — simplest fail-closed; no
legitimate need for escapes or non-ASCII in labels. `.tofu` forms banned now although we use Terraform (a later
OpenTofu switch must lift it on purpose). The proofs live in `test-guardrails.sh` (no new file, no `ci.yml`
change, locks unchanged). Local script execution was not available in this session → CI `iac` is the run.

## Round 4 — claude-security R3 = claude-qa Q1 @ 59fd998 (+ security non-blocking N-BOM)
Detail: private repo, QA note 9dddf97 and security note 166a29a. Fix = two more fail-closed G0 checks:

| Item | Fix | Seeded fixtures (block "T-0062 round 4") |
|------|-----|------|
| R3/Q1 a path the `for f in $(tf_files)` loops split (whitespace) or glob-expand (`* ? [`) is never read by the per-file rules, Terraform loads it | G0 (c): `FAIL` on any path component under `infra/` (outside `.terraform/`) with a character outside `[A-Za-z0-9._-]` (`LC_ALL=C find -name '*[!A-Za-z0-9._-]*'`, so a newline is caught too), and on an infra dir argument outside `[A-Za-z0-9._/-]` | Decrypt grant in `a b.tf`; in module dir `x y/` (referenced by a module block); in `mai[n].tf` (expands to the existing `main.tf`); infra dir path with a space; + 1 neutral (`. _ -` in file and dir names) |
| N-BOM a leading UTF-8 BOM hides line 1 from every `^`-anchored rule | G0 (d): `FAIL` on any `*.tf` with the BOM bytes (`find -exec grep`, no path splitting) | Decrypt grant behind a BOM |

"Prove the current guard misses it": local script runs are not approved in this session, and a bypass switch
in the guard would be a hole. So each seed uses `blind()`: it must FAIL G0 and no other gate (G1–G13) may report
it. The same grant in a plain path fails G10 (existing control "G10 kms grant with Decrypt"), so a G10-silent
run is the proof that the pre-fix guard (no G0 (c)/(d)) passed it. CI `iac` on the new head is the run.

Defaults decided: allow-list over quoting every loop (one check, every loop stays as is, the reviewers' fix);
BOM check added now (cheap, same gate). Not done (follow-up issue): symlinks under infra/ and local module
`source` paths outside infra/ (security N-src; none today).

## Round 5 — claude-security R4 @ 94a7130 (+ claude-qa N9, same class; security non-blocking N-TFVARS-JSON)
Detail: private repo, security note `2026-12-11_0430_PR114-115-round4.md`, QA note `…_0330_…round4-detail.md`.

| Item | Fix | Seeded fixtures (block "T-0062 round 5") |
|------|-----|------|
| R4/N9 Terraform loads module code from wherever `module.source` points; the rules read only `infra/` outside `.terraform/` | G0 (e): every `module` block needs exactly one direct `source = "./…"` / `"../…"` line (components `[A-Za-z0-9._-]`), resolved lexically to an EXISTING directory inside the infra dir, no `.terraform` component; else `FAIL`. One-line module blocks, missing source, non-literal source fail too. `FAIL` on any symlink under `infra/` (outside `.terraform/`) and on a symlinked infra dir | blind(): Decrypt grant via `./.terraform/m`; via `../../../<outside dir>`; via an absolute path; registry source; `git::`; `https://`; `s3::`; grant through a symlinked dir with a clean `./linked` source. expect 1: symlinked file, one-line block, no source, missing dir. 1 neutral (`./sub`, `../../modules/./platform/../probe-mod_v2` + providers map) |
| N-TFVARS-JSON (optional, small) | G5 also matches `*.tfvars.json` | `G5 tracked terraform.tfvars.json` (runs where git exists = CI `iac`) |

Defaults decided: allow-list of the source string + lexical resolution (no `realpath`: symlinks are banned
outright, so lexical = physical); the target must exist (Terraform would fail anyway; fail closed); `.terraform`
stays pruned for the symlink scan (CI runs after `init`, which may link provider binaries there — nothing in
there is reachable once module sources cannot point into it). Out of scope here → follow-up issue (plan-JSON
check): `module` blocks inside `*.tftest.hcl` (test-only, never applied), `case "$root"` without `LC_ALL=C`
(CI-fixed root), QA N10 (`:` in root).

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-10 claude-devops: claimed → active; built; → review (one PR, pushed with T-0067 in one batch)
- 2026-12-10 claude-devops: rebased on main dc3ce0f before push (session resumed after usage limit)
- 2026-12-10 claude-devops: round 2 (security B1–B3 + N1, QA N1/N2/N4) — fixes + 15 fixtures; local script
  execution was not available in this session, so CI job `iac` on the new head is the evidence (see PR comment)
- 2026-12-11 claude-devops: round 3 (security R1/R2, QA N7) — G0 fail-closed gate + 8 fixtures + 4 terraform
  proofs; card stays in review; CI `iac` on the new head is the evidence
- 2026-12-10 claude-devops: round 4 (security R3 = QA Q1, + N-BOM) — G0 (c) path allow-list + G0 (d) BOM,
  5 blind fixtures + 1 neutral; card stays in review; CI `iac` on the new head is the evidence
- 2026-12-10 claude-devops: round 5 (security R4, QA N9, + G5 tfvars.json) — G0 (e) module-source allow-list +
  symlink FAIL, 8 blind + 4 seeded + 1 neutral + 1 G5; card stays in review
- 2026-12-10 claude-orch: merged (#114); card moved to done/
