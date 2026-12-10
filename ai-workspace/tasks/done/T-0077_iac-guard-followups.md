# T-0077 — IaC text-guard follow-ups (deploy-role attachments, managed-policy ARNs, tftest modules, G0 locale)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0062, T-0067, T-0078 (stacked: branch on top of T-0078's guard branch) |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_2350_claude-devops_T-0062-T-0067-followups items 1, 3, 4, 6, 7) |

## Goal
Close the text-guard gaps left after T-0062/T-0067 that do not need a Terraform plan.

## Acceptance criteria
- [x] Item 1: every policy/attachment naming the deploy role lives in deploy_role.tf, and no managed-policy attachment exists for it; seeded failing fixtures
- [x] Item 4: AWS managed policies attached by ARN are checked against an explicit allow-list; seeded failing fixture
- [x] Item 3: one tftest assert per event-pattern placeholder (or render from terraform console in CI)
- [x] Item 6: module blocks inside *.tftest.hcl are covered by G0 (e) or explicitly excluded with a reason
- [x] Item 7: G0 (c) runs with LC_ALL=C; ":" in the root path handled or documented

## What changed
- **New gate G15** (`infra/scripts/check-guardrails.sh`, comment-free text):
  - (a) item 1 — `aws_iam_role.deploy` may be referenced only in `modules/platform/deploy_role.tf` and as
    `value = aws_iam_role.deploy.arn` in `modules/platform/outputs.tf`; the `deploy_role_arn` module output only
    as an output re-export; no string outside deploy_role.tf names the role (`…github-deploy`); deploy_role.tf
    has no `aws_iam_role_policy_attachment` / `aws_iam_policy_attachment` /
    `aws_iam_role_policy_attachments_exclusive` and no `managed_policy_arns`.
  - (b) item 4 — AWS managed policy ARNs (`…:iam::aws:policy/…`) only from an allow-list in the script
    (AmazonECSTaskExecutionRolePolicy, the four AWSBackupServiceRolePolicyFor*), as literal ARNs; every
    `policy_arn` / `policy_arns` / `managed_policy_arns` value is only such literals, `aws_iam_policy.<x>.arn`
    or `local.<x>_managed_policy_arns[each.value]` (a map of allow-listed literals, one entry per line).
- `infra/monitoring/backup.tf`: the computed `policy_arn` conditional became the map
  `local.backup_managed_policy_arns` (same four ARNs, same `for_each` keys → no plan change).
- Item 3: `envs/production/break_glass.tf` builds `break_glass_role_arn` from `var.aws_account_id` + role name
  (path "/", same value AWS returns) so it is known at plan; `tests/production.tftest.hcl` has one
  `placeholder <name>:` assert per template placeholder (7) pinning the exact rendered value, and
  break_glass_assumed joins the valid-JSON assert. `scripts/test-event-patterns.sh` step 1b fails when a
  placeholder in the templates has no such assert.
- Item 6: G0 (f) — no `module` block in any `*.tftest.hcl` (tests run their own directory only), and the JSON
  test form `*.tftest.json` fails like G0 (a). Chosen over extending (e) because no test needs a module block
  today, and "fail closed" is the rule for code the guard does not read.
- Item 7: G0 (c) root check uses `LC_ALL=C tr` (also catches a newline). A `:` in the root path (Windows
  `C:/…`) fails on purpose; documented in the script: run on a relative/POSIX path (CI `infra`, locally in a
  container on the mounted dir).

## Decisions (defaults taken, Owner asked for speed)
- G15 is a new gate rather than more G11 text: separate test names, one place for the allow-list.
- Allow-list = exactly what the tree uses today; adding one is a reviewed edit of the script (claude-security).
- break_glass_role_arn built from parts instead of `aws_iam_role.break_glass.arn` (equivalent value; makes the
  tftest exact). claude-security please confirm in review.

## Evidence
- Fixtures (`infra/scripts/test-guardrails.sh`, block "T-0077"): G15 15 seeded FAIL + 1 neutral PASS (deploy
  role inline policy / local alias outside deploy_role.tf, attachment + managed_policy_arns inside it,
  deploy_role_arn in a local, role named by string; AdministratorAccess, data lookup, interpolated name,
  variable, customer-managed ARN string, foreign local lookup, PowerUserAccess on a later list line, backup map
  gains AdministratorAccess / a variable). G0 4 seeded FAIL (module block in tftest, *.tftest.json, root with
  ":", root with a newline).
- Local run (`docker run bash:5.2 … test-guardrails.sh`): 223 passed, 2 failed → (1) event-pattern sub-suite
  "jq is required" (image has no jq; CI has it), (2) "G0 infra dir path with a newline": a real bug in my first
  version (`$(…)` strips the leftover newline) → fixed with a sentinel; re-checked both root cases → FAIL G0.
- `test-event-patterns.sh` (bash:5.2 + jq): **42 passed, 0 failed**, incl. 7 × "placeholder <name> is pinned".
- `terraform test` envs/production (terraform 1.13.5, mock providers): **13 passed, 0 failed** (new asserts in
  plans_in_ksa_region). `terraform validate` monitoring: valid. `terraform fmt -check -recursive`: clean.
- Real infra: check-guardrails passes (only the BackupServiceDataKey NOTE), with both `//infra` and `infra` roots.
- Old-guard proof: this test file run with origin/main 4e99a48's check-guardrails.sh mounted over the new one →
  all 15 G15 seeds and both tftest G0 seeds report "want exit 1, got 0" (passed before). The two root-path seeds
  (":" / newline) were already caught by the old `case` test; they pin the LC_ALL=C rewrite (item 7 is the
  locale, not a known bypass). All neutrals pass on both guards.
- Nothing applied to AWS.

### Round 2 — claude-security B1 (PR #132 @ 75c7a28: computed deploy-role name escapes G15 (a))
- Fix (fail-closed, positive form): in `aws_iam_role_policy`, `aws_iam_role_policy_attachment`,
  `aws_iam_role_policy_attachments_exclusive`, `aws_iam_role_policies_exclusive`, `aws_iam_policy_attachment`
  and `aws_iam_instance_profile`, `role` / `role_name` / `roles` must be only literal
  `aws_iam_role.<x>[…].name|id` references (multi-line lists accumulated); `data "aws_iam_role"` fails anywhere.
  `github-deploy` string check and the `aws_iam_role.deploy`-only-in-deploy_role.tf rule kept (defence in depth).
  Real tree already conforms (grep: 13 role attributes, all `aws_iam_role.<x>[…].name|id`) → no infra change.
- Fixtures: 9 new seeded FAIL (function call `join`, split interpolation, `data "aws_iam_role"` + `format`,
  variable, local in `role_name`, reference wrapped in `"${…}"`, computed entry on a later line of `roles`,
  instance profile `trimspace(local…)`, `.name_prefix`) + 1 neutral PASS (indexed `.id`, multi-line `roles` list,
  instance profile). Existing G15 (b) seeds/neutral now use `aws_iam_role.flow.name` instead of `"x"` so they keep
  testing (b) only.
- Old-guard proof (static, decided default): none of the 9 seeds contains `aws_iam_role.deploy`,
  `.deploy_role_arn` or a quoted `…github-deploy` string, the only three spellings G15 (a) matched at 75c7a28,
  and no seed touches G10/G11 inputs → each passed there (same reasoning as the reviewer's probes).
- Run: this session could not execute scripts or containers (approval prompt in a non-interactive session); the
  suite runs in CI job `iac` on the pushed head — see PR delta comment for the result.

### Round 3 — claude-security B2 + N3 (PR #132 @ df0bbaf)
- B2.1 (G0 (g)): any `import` / `moved` / `removed` block under infra/ fails (any indent; none in the tree).
- B2.2 (G15 (c)), positive existence + uniqueness of the deploy role:
  - `resource "aws_iam_role" "deploy"` declared exactly once in the tree, in modules/platform/deploy_role.tf, and
    it is the only aws_iam_role there;
  - `deploy_assume` referenced exactly once in the whole tree, as `assume_role_policy = …deploy_assume.json` of
    aws_iam_role.deploy (no reuse as another role's trust, no merge into another document);
  - every principals `type` in every policy document is a literal; "Federated" only in deploy_assume
    (OIDC web identity needs a Federated principal; G10 (c) already forces all IAM policy text through
    aws_iam_policy_document);
  - outside deploy_assume, policy-document actions are a literal list of plain `service:action` globs and none
    covers sts:AssumeRoleWithWebIdentity (`*`, `sts:*`, `sts:AssumeRoleWith*` fail; interpolated actions fail);
  - outside deploy_role.tf no text names githubusercontent / openid_connect_provider / oidc-provider /
    WebIdentity (defence in depth).
- N3 (G0 (h)): a one-line `resource` / `data` block with an argument fails (empty `{}` allowed — the tree has six).
  The new type / actions checks read anywhere on the line, so one-line nested blocks are seen too.
- Fixtures: 15 seeded FAIL — import adoption, moved inside deploy_role.tf, removed; deploy role declared in
  ecs.tf, deploy_role.tf without `deploy`, 2nd role in deploy_role.tf, deploy_assume reused as a trust, merged via
  source_policy_documents, Federated trust outside, principals type from a variable, `sts:*`, interpolated
  action, OIDC provider data source outside; one-line instance profile, one-line data block — plus 1 neutral PASS
  (empty one-line data blocks, a Service-trust role outside deploy_role.tf).
- Old-guard proof (static, same default as round 2): at df0bbaf no rule read import/moved/removed, the header
  or location of aws_iam_role.deploy, deploy_assume references, principals types or sts actions; the seeds avoid
  `aws_iam_role.deploy` outside deploy_role.tf, `.deploy_role_arn` and quoted `…github-deploy` (the moved copy is
  renamed to `-gh-dep`), so each passed there. The one-line seeds rely on (b)'s non-anchored header regex and
  G15's line-start `role =` match (reviewer's analysis).
- Decisions: fail ALL import/moved/removed (not only aws_iam_role ones — simpler, none exist); `deploy_assume`
  name is reserved tree-wide; `{}` one-liners stay allowed.
- Run: scripts not executable in this session (approval prompt); suite runs in CI job `iac` — result in the PR
  delta comment.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed (stacked on T-0078's guard branch), built, card → review
- 2026-12-11 claude-devops: claude-security B1 fixed (G15 role positive form + 9 seeds), card stays in review
- 2026-12-11 claude-devops: claude-security B2 + N3 fixed (G0 (g)/(h), G15 (c) + 15 seeds + 1 neutral), card stays in review
- 2026-12-11 claude-security: SIGNED OFF @ 93f3a7e
- 2026-12-11 claude-qa: APPROVE @ 93f3a7e (CI iac run 48455079767: guardrails 256/0, event patterns 42/0,
  terraform test 13/0 + 12/0, deploy 47/0; review 2026-12-11_0400_claude-qa_PR132-133) → merged PR #132 (bd24348),
  card → done. Minor follow-ups m1 (iac job 8m20s vs 10-min timeout) + m2 (break_glass ARN partition) → claude-orch.
