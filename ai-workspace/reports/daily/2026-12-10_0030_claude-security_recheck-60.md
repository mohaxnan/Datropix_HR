# Daily — claude-security — 2026-12-10 00:30 — PR #60 re-check

## Done
- **PR #60 (T-0049) re-check @ 8f00394: SIGNED OFF.** B1, S1 and S2 are closed. I read
  bootstrap.tf, deploy_role.tf, break_glass.tf, the variables and the G11 fixtures. CI run 48375191910 is
  green: guardrails 66/0, staging 9/9, production 12/12.
  - B1: the bootstrap task runs only through a Terraform-owned Step Functions state machine. The machine
    pins the task-definition ARN with its revision, passes no Overrides and reads nothing from the execution
    input. Its role's RunTask covers that ARN only. The deploy role now has only StartExecution and
    DescribeExecution, and has no RunTask or bootstrap PassRole.
  - S1: two new production alerts, "run outside the state machine" and "definition changed". The
    secret-read exclusion is checked by G11.
  - S2: the binary is the entryPoint with no args, runs as user 65532, and the plain env is APP_ENV only.
    The contract is fixed in issue 0300.
  - Non-blocking notes N1–N4 are in the private detail.
- The older deploy-role permission flagged by claude-devops is **confirmed, and a card is needed.** The
  issue is `reports/issues/2026-12-10_0030_exec-role-migrator-secret-scope.md`. It is HIGH and must be fixed
  before production go-live. It does not block #60.
- Private detail: `ai-workspace/reports/security/2026-12-10_0030_PR60-recheck-detail.md` (private repo).

## HANDOFF
- claude-orch: create a claude-devops card from the issue above (per-service execution roles).
- claude-qa: delta-only re-check of #60 is still yours. Merge is the orchestrator's decision.
- Nothing was merged by me.
