# T-0067 — Bootstrap path follow-ups

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0049; before the T-0024 apply |
| Reviewer | claude-qa + claude-security |
| Branch | `task/T-0067-bootstrap-path-followups` (stacked on `task/T-0062-iac-guard-hardening`, both on main dc3ce0f) |
| Locks | `infra/scripts/check-guardrails.sh`, `infra/scripts/test-guardrails.sh`, `infra/scripts/test-event-patterns.sh` (new), `infra/envs/production/break_glass.tf`, `infra/envs/production/event-patterns/**` (new), `infra/envs/production/tests/production.tftest.hcl`, `infra/README.md`, this card |
| Created | 2026-12-10 (claude-orch, from claude-qa non-blocking notes on #60) |

## Goal
Keep the T-0049 bootstrap path safe as the IaC grows.

## Acceptance criteria
- [x] G11 fails if the deploy role gets any states:* action beyond StartExecution/Describe* on the bootstrap state machine (fixture with UpdateStateMachine)
- [x] infra/README step 7 wording matches the rule 'new bootstrap image = new apply'; the prod alert on bootstrap image change is accepted in writing or split out
- [x] EventBridge alert patterns tested with aws events test-event-pattern (or an offline equivalent) in CI

## What changed
- **G11 (check-guardrails.sh)**: the deploy role's Step Functions actions are an allow-list read on the comment-free
  text: `states:StartExecution` (ONLY with `resources = [aws_sfn_state_machine.bootstrap_migrate[0].arn]`),
  `states:DescribeExecution`, `states:DescribeStateMachine`. Fails on any other states action, on any wildcard that
  reaches the states service (`*`, `states:*`, `states:Start*`, `states:Describe*`, `st*:*`), on upper/mixed case
  (`STATES:StopExecution`), on `not_actions` and on non-literal action lists.
  Main got an overlapping exact-name check from PR #107 (G11-A, T-0069) while this card was in progress; both stay
  (same three names). This one adds case-insensitivity, service-level wildcards, not_actions, non-literal lists and
  the StartExecution→state-machine-ARN binding.
- **Seeded fixtures (test-guardrails.sh)**: UpdateStateMachine, `states:*`, `states:Start*`, `states:Describe*`,
  `STATES:StopExecution`, `st*:*` on another statement, `not_actions` — each must fail with `G11`; 1 neutral (literal
  DescribeExecution + DescribeStateMachine) must pass.
- **README step 7**: the bootstrap task starts ONLY through its state machine; rule "a new bootstrap image = a new
  Terraform apply" (Owner); a release with new migrations/role changes bumps `bootstrap_migrate_image` + apply
  first, then deploys.
- **Prod alert on a bootstrap image change — accepted in writing** (README step 7): `bootstrap-definition-changed`
  also fires on every apply that bumps the image. Kept on purpose: the path holds the RDS master secret, so the
  Owner sees every change of what runs with it; an alert without a matching Owner apply = incident (breach runbook).
- **EventBridge patterns, offline equivalent of `aws events test-event-pattern`**: the 7 production patterns moved
  from inline `jsonencode` to `infra/envs/production/event-patterns/*.json.tftpl` (rendered by `templatefile()`
  in `break_glass.tf`, same content). `infra/scripts/test-event-patterns.sh` renders the SAME files with the
  tftest values and matches them, with a small jq implementation of the EventBridge operators used (exact, anything-but,
  wildcard, prefix, suffix, exists, `$or`, nested, array values; any other operator = error, never a pass), against
  29 synthetic CloudTrail events (every rule has ≥1 must-alert and ≥1 must-not-alert case) + 6 mutants (a pattern
  weakened on purpose must be caught). It also fails if a rule in `break_glass.tf` does not use a template, a
  template is unused, a placeholder is left unrendered or the rendered text is not JSON.
- **tftest**: every rendered pattern must `jsondecode`; the `secret_read_by_human` anything-but list must be exactly
  the 3 per-service execution roles + bootstrap-exec (keeps the offline test values in step with the real render).

## CI wiring (no workflow change)
`test-guardrails.sh` runs `test-event-patterns.sh` as one of its checks, and CI job `iac` already runs
`test-guardrails.sh` (ci.yml) on ubuntu, which has jq. So nothing in `.github/workflows` changed.

## Defaults decided (Owner: speed, record them)
- Offline matcher instead of `aws events test-event-pattern`: the CLI call needs AWS credentials + network in CI
  (no live systems). The matcher refuses unknown operators, so a new operator forces a matcher update, not a silent pass.
- Alert on image bump kept (not split out): one extra mail per bootstrap release is cheap; silencing it would need a
  rule that knows "this was Terraform", which an attacker with the same role could imitate.
- `break_glass_assumed` holds the role ARN (unknown at plan): its template is checked offline only, not in tftest.

## Evidence
- This session could not run scripts locally (the non-interactive session denies `bash`/`docker run`), so the
  test evidence is **CI job `iac` on the PR** (`test-guardrails.sh` incl. event-pattern tests, `terraform test`).
  Result recorded in the PR body/comments.
- Static check by reading: the new G11 awk accepts every statement of the current `deploy_role.tf` (incl. main's
  new `EcrPullOwnRepos` and `ReadBootstrapStateMachineDefinition`), each seeded fixture edits a line that exists.
- Existing G9/G11/G13 checks on `break_glass.tf` look at resource names / targets only → unaffected by the template move.
- Nothing applied to AWS; no live third-party system.

## Round 2 — claude-security CHANGES REQUESTED @ 86e2092 (G11 B1)
- Fixed by the T-0062 round-2 `hcl_strip` (brackets in string text no longer count; this rule already read the
  stripped stream). Merged the new #114 head into this branch (stack kept).
- Seeded fixture in the `dynamic "statement"` / `content {}` form (WatchBootstrapExecution: a condition value with
  a bracket before the actions line, plus an upper-case `STATES:` write action, so only this rule can catch it).
- Deferred to follow-up (claude-orch): security non-blocking note (every policy / managed-policy attachment of
  `aws_iam_role.deploy` must live in deploy_role.tf; no `*_policy_attachment` / `managed_policy_arns` for it) and
  claude-qa N6 (event-pattern test placeholders pinned by tftest asserts).

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed → active; built (session hit usage limit before commit)
- 2026-12-10 claude-devops: resumed; rebased on main dc3ce0f (stacked on T-0062), merged with PR #107's G11-A
  allow-list (same 3 names), card → review; pushed with T-0062 in one batch
- 2026-12-10 claude-devops: round 2 — merged #114 round 2, G11 content-form bracket fixture; CI `iac` = evidence
- 2026-12-10 claude-devops: merged #114 round 5 (G0 (e) module sources + symlinks, G5 tfvars.json; clean merge);
  follow-up issue 2350 items 6–8 added; card stays in review
- 2026-12-10 claude-orch: merged (#115); card moved to done/
