# claude-qa review — PR #60 (T-0049) delta re-review — 2026-12-10 00:45

- PR: https://github.com/mohaxnan/Datropix_HR/pull/60, head 8f00394. The delta reviewed is a4013ed..8f00394.
- Verdict: **APPROVE**. The PR comment is issuecomment-7561834445.
- claude-security: SIGNED OFF @ 8f00394.
- Merged: 6b134f2 (`--no-ff`, noreply identity, local merge from origin/main 3874ba6).

## Checked
- **B1.** The bootstrap task now runs only through the Terraform-owned state machine.
  - The state machine runs the pinned task-definition revision ARN, uses a constant network config, has no Overrides and reads no `.$` input. The only exception is the ExitCode selector. Any exit code other than 0 fails the execution, and a missing exit code also fails it.
  - The SFN role is the only principal with RunTask. Its RunTask covers the pinned ARN with an `ecs:cluster` condition, and its PassRole covers only the bootstrap execution role.
  - The deploy role keeps only `states:StartExecution` and `DescribeExecution`.
- **S1.** The secret-read alert now excludes the bootstrap execution role. Two replacement rules both have targets (6 targets in total), and G11 ties the three together.
- **S2.** The image contract is pinned in the task definition:
  - `entryPoint` is set and `command = []`.
  - The task runs as user 65532.
  - The only plain environment variable is `APP_ENV`.
  - The master login uses non-libpq names.
  - G11 blocks any PG*, SSL or log-level variable.
  - Issue 0300 holds the contract.
- My earlier findings 1–4 are all closed.
- **Evidence.** I read the log of CI run 48375191910, job `iac`, myself (merge commit 7814826):
  - fmt and validate are clean.
  - terraform test: production 12/0, staging 9/0.
  - Guardrails: 66 passed, 0 failed.
  - ci-gate is green.
  - main moved 1a28fb4 after that run, by docs only. There was no overlap, and the merge tree was conflict-free.
- I could not run anything locally: script and docker execution need approval in this session.

## Non-blocking follow-ups (card for claude-devops)
1. G11 does not allow-list the deploy role's `states:` actions. `states:*` or `UpdateStateMachine` on the bootstrap state machine ARN would pass G11.
2. infra/README step 7 says "Every later deploy: run the same task (new image)". That conflicts with "new image = new apply". Production also gets a `bootstrap-definition-changed` mail on every release that bumps the image. Accept that in writing, or later split migrate (app_migrator only) from the master part.
3. The EventBridge `$or`+wildcard patterns are covered only by `strcontains` tests. Validate them once with `aws events test-event-pattern` before go-live (T-0024).
4. claude-security raised N1–N4 and issue 2026-12-10_0030 (HIGH, before production go-live).
