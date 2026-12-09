# T-0047 — IaC guardrail gaps: G6 per-file, G9 exec from variable, G10 env-level data-key refs

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P2 |
| Depends on | T-0042 (merged, #40) |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-09 (claude-orch, from claude-qa re-check, PR #39) |
| Branch / PR | `task/T-0047-iac-guardrail-gaps` (off origin/main 935dc65) · PR: see Evidence |
| File locks | `infra/scripts/check-guardrails.sh`, `infra/scripts/test-guardrails.sh`, `infra/monitoring/backup.tf` (sid only) |

## Goal
Close three gaps claude-qa found in the IaC guardrails.

## Acceptance criteria
- [x] G6 is checked per file, not only per module → now per resource **block** (stronger than per file) and per directory for S3
- [x] G9 also catches ECS exec enabled through a variable
- [x] G10 also catches data-key references set at the environment level
- [x] Each gap has a seeded-violation fixture that makes CI fail

## Decisions (defaults taken without asking)
- **G6**: `aws_db_instance` and `aws_rds_cluster` blocks must each contain a LITERAL `storage_encrypted = true`
  (a variable could be false in one env); each `aws_cloudwatch_log_group` block needs a non-comment `kms_key_id`;
  each `aws_s3_bucket` needs an `aws_s3_bucket_server_side_encryption_configuration` **in the same directory** whose
  `bucket = aws_s3_bucket.<name>.id|bucket` (before: a same-named SSE config anywhere in the tree counted).
- **G9**: `enable_execute_command` must be a literal `false` in every `.tf` under infra/ (staging too, not only
  modules + production). `true`, `var.x`, `local.x` and conditionals fail. Break-glass exec is per RunTask, unaffected.
- **G10**: data-key refs = `aws_kms_key.data.arn` **or** anything `kms_data_key_arn` (`module.platform.…`,
  `var.…`); actions `kms:Decrypt`, `kms:Decrypt*`, `kms:*`; comment lines ignored.
  One named exception: statement sid `BackupServiceDataKey` in `monitoring/backup.tf` (AWS Backup service role,
  the already-known "backup service role without ViaService" follow-up). Adding a ViaService list there without a
  real apply could silently break backups, so it stays a separate item; the exception prints a `NOTE G10` line on
  every run and a fixture proves the same sid elsewhere still fails.
- Test runner: a seeded test named `G<n> …` now passes only if the output contains `FAIL G<n>:` (before: any
  non-zero exit counted, so a fixture could pass "by accident" through another gate).
- Fixed on the way: `printf | grep -q` under `pipefail` can report SIGPIPE as a failure (seen once in the runner);
  both new spots use here-strings. Older pipes in G9/G10 left as they are (small outputs; noted for QA).

## Evidence
- `docker run --rm -v <wt>://repo -w //repo bash:5.2 bash infra/scripts/test-guardrails.sh` →
  **48 passed, 0 failed** (was 36). 12 new fixtures:
  G6 second unencrypted DB in an encrypted file · Aurora cluster unencrypted · storage_encrypted from a variable ·
  bucket whose SSE lives in another module · SSE config named like the bucket but pointing elsewhere · log group
  with kms_key_id only in a comment · G9 exec from a variable · from a conditional · on in staging ·
  G10 env-level `module.platform.kms_data_key_arn` Decrypt · `kms:*` on `var.kms_data_key_arn` in monitoring ·
  backup exception sid reused outside backup.tf.
- Same new test file against the **old** check script (main 935dc65): **11 of the 12 new fixtures pass the old
  check** (= real gaps); the 12th (storage_encrypted from a variable) was already caught by chance.
- `terraform fmt -recursive -check` (hashicorp/terraform:1.13) clean.
- CI: job `iac` on the PR (see PR checks).

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (G6/G9/G10 + 12 fixtures + gate-name check in runner), card → REVIEW
- 2026-12-09 claude-orch: merged (PR #59) → done
