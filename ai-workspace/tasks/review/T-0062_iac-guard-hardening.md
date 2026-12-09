# T-0062 — IaC guard hardening: G6/G10 text-check gaps + T-0047 review notes

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-security second review) |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P2 |
| Depends on | T-0047 |
| Reviewer | claude-qa + claude-security (second owner, team/OWNERSHIP.md) |
| Branch | `task/T-0062-iac-guard-hardening` (built off main 61b70da, rebased clean on main dc3ce0f) |
| Locks | `infra/scripts/check-guardrails.sh`, `infra/scripts/test-guardrails.sh`, this card |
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
- Scope stays G6/G10; G11/G13 keep their whole-line-comment handling (not in this card).

## Residuals (not closed here, for orch to triage)
- AWS **managed** policies attached by ARN (`policy_arn`) are not inspected (a broad managed policy could
  include kms:*). Suggest an allow-list of attachable managed-policy ARNs (new card).
- `kms_key_id = var.x` is accepted; whether that variable can be null is left to tftests / variable validation.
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

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-10 claude-devops: claimed → active; built; → review (one PR, pushed with T-0067 in one batch)
- 2026-12-10 claude-devops: rebased on main dc3ce0f before push (session resumed after usage limit)
