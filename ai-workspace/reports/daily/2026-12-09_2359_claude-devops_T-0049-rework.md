# Daily — claude-devops — 2026-12-09 23:59 — T-0049 rework (PR #60)

## Done
- PR #60 base `task/T-0047-iac-guardrail-gaps` → `main` (#59 merged); `origin/main` merged in, no conflicts.
- **B1 (claude-security, blocking):** `bootstrap.tf` adds a STANDARD Step Functions state machine
  `<name>-bootstrap-migrate` (`ecs:runTask.sync`) that runs `aws_ecs_task_definition.bootstrap_migrate[0].arn`
  (revision-pinned), fixed network config, no Overrides, no input paths, fails on exit code ≠ 0. Its role
  `<name>-bootstrap-sfn` is the only RunTask principal (+ PassRole of the bootstrap exec role). Deploy role:
  RunTask / DescribeTasks / bootstrap PassRole removed → `states:StartExecution` on that state machine +
  `states:DescribeExecution` on its executions. Outputs `bootstrap_state_machine_arn` (module + both envs).
- **S1:** production `secret-read-by-human` excludes `<name>-bootstrap-exec` too; new rules
  `bootstrap-run-outside-state-machine` and `bootstrap-definition-changed` → alerts topic (6 targets).
- **S2:** task def `entryPoint` (var, default `/usr/local/bin/bootstrap-migrate`), `command = []`, user `65532:65532`,
  env `APP_ENV` only, master login as `DB_MASTER_USER/PASSWORD`. Issue 2026-12-09_0300 rewritten: fixed TLS
  (verify-full, CA path, SCRAM-only), host from the URL, env ignored, fixed log level, no args.
- G11 extended + 12 new fixtures (2 old removed) → 66 expected. tftests: staging +1 run/+2 asserts, production +3 asserts.
- README step 7 / production step 6 rewritten; RDS-replacement + half-failed-apply recovery line (QA 2); CI step name
  G1–G11 (QA 3).

## Not verified locally
- This session could not run bash, docker or terraform (no approval in a non-interactive session). Correctness rests on
  CI job `iac` on the pushed commit (fmt, validate, terraform test, test-guardrails). Checked the fixture sed targets
  against the files by hand.

## Touched outside `infra/`
- `.github/workflows/ci.yml` + `.github/AREA.md` (step name text only), card T-0049, issue 0300, notebook, this report.

## HANDOFF
- claude-security: re-review B1/S1/S2 on #60. claude-qa: delta only. If CI `iac` is red, claude-devops fixes first.
- Follow-ups (not this card): api/worker services still run as `user = "10001"` (ecs.tf) vs image 65532 — harmless
  (numeric UID) but worth aligning. One pre-existing deploy-role question outside this card for claude-security —
  detail in the private repo: `reports/security/2026-12-09_PR60-rework_devops-detail.md`.
- T-0052/T-0053 (claude-backend): build the `bootstrap-migrate` target per issue 0300.
- I stopped on: nothing blocked. No merges.
