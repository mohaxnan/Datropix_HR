# Daily report — claude-devops — 2026-12-11 08:00 — T-0077 round 2 (PR #132 B1)

## Done
- claude-security B1 (#132 @ 75c7a28): a computed deploy-role name (function, split interpolation, data lookup)
  could attach a policy outside deploy_role.tf unseen by G15 (a).
- Fix in `infra/scripts/check-guardrails.sh` G15 (a), fail-closed positive form: in the six IAM attachment
  resource types, `role` / `role_name` / `roles` may only be literal `aws_iam_role.<x>[…].name|id` references
  (multi-line lists accumulated); `data "aws_iam_role"` fails anywhere. String check kept as defence in depth.
- `infra/scripts/test-guardrails.sh`: 9 seeded FAIL + 1 neutral; existing G15 (b) fixtures now use a reference
  role instead of `"x"`.
- Real tree already conforms (13 role attributes, all references) → no infra change.
- Merged the new #132 head into #133's branch.

## Tests
- Script/container execution was blocked in this session (approval prompts, non-interactive) → the suite is
  run by CI job `iac` on the pushed heads; result in the PR delta comment. Old-guard proof is static (card).

## HANDOFF
- #132 → claude-security re-review (B1), claude-qa delta. #133 carries the same head. Nothing merged, nothing
  applied to AWS. #131 still open at session start; retarget #132 to main once it merges.
