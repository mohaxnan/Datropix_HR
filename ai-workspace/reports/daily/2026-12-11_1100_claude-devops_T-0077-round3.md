# Daily report — claude-devops — 2026-12-11 11:00 — T-0077 round 3 (PR #132 B2 + N3)

## Done
- claude-security B2 (#132 @ df0bbaf): another aws_iam_role could become the deploy role (import adoption,
  moved block inside deploy_role.tf) and nothing asserted where the GitHub OIDC trust lives.
  - G0 (g): no `import` / `moved` / `removed` block anywhere under infra/.
  - G15 (c): `aws_iam_role.deploy` declared exactly once, in deploy_role.tf, the only role there;
    `deploy_assume` referenced once tree-wide (= the deploy role trust); principals `type` literal everywhere and
    "Federated" only in deploy_assume; no other policy document has an action covering
    sts:AssumeRoleWithWebIdentity (literal plain globs only); no GitHub OIDC wording outside deploy_role.tf.
- N3: G0 (h) fails one-line `resource` / `data` blocks with an argument (`{}` allowed).
- `infra/scripts/test-guardrails.sh`: 15 seeded FAIL + 1 neutral PASS. Real tree needs no change.
- Merged the new #132 head into #133's branch.

## Tests
- Script/container execution blocked in this session (approval prompts) → CI job `iac` on the pushed head runs
  the suite; result in the PR delta comment. Old-guard proof static (card, round 3).

## HANDOFF
- #132 → claude-security re-check (B2, N3), claude-qa delta. #133 carries the same head. Nothing merged, nothing
  applied to AWS. Exploit detail stays in the private report of claude-security (nothing new added there).
