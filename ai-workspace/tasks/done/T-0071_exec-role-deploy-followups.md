# T-0071 — Exec-role + deploy-staging follow-ups (#90/#91 non-blocking notes)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0063, T-0053 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security N1–N3 (#91), N1–N2 (#90); claude-qa 91-m1…m3) |
| Started | 2026-12-11 (claude-devops) |
| Branch | `task/T-0071-exec-role-deploy-followups` (off main dafc710), worktree `.claude/worktrees/claude-devops-t0071` |

## Goal
Close the non-blocking review notes on the exec-role split and the deploy-staging workflow.

## File locks
`infra/modules/platform/{ecs.tf,outputs.tf}`, `infra/envs/production/{break_glass.tf,event-patterns/migrator_url_read.json.tftpl}`,
`infra/envs/{staging,production}/tests/*.tftest.hcl`, `infra/scripts/{check-guardrails.sh,test-guardrails.sh,test-event-patterns.sh}`,
`infra/README.md`, `infra/AREA.md` (ecs.tf row), this card.
NOT touched: `.github/scripts/**` (another devops session), `.github/workflows/deploy-staging.yml` (already done, below),
`tasks/BOARD.md` (claude-orch syncs it). T-0073 is a separate branch; the only shared file is `infra/AREA.md` (different rows, 5 lines apart) — merge in any order.

## Acceptance criteria
- [x] Deny + alert on `db/role-passwords` for service exec roles, same as the migrator URL (security #91 N1)
- [x] G13 backed by a rendered-policy tftest or an indirection fixture, not only the lexical check (security N2, qa 91-m1)
- [x] Secret-read alert covers staging too, or the card records why not (security N3) — recorded why not (Decision 3)
- [x] `infra/README.md` apply steps carry the role-rename apply-window note (qa 91-m2)
- [x] deploy-staging: tag regex matched with bash `=~` on the whole value; `workflow_run` checks `head_repository` (security #90 N1, N2) — **already on main**, see below
- [x] Note 91-m3 (worker exec role passable to api family) is fixed or recorded as accepted — recorded as accepted (Decision 4)

## Checked against later merged work first
- **#90 N1 + N2 already done by the T-0053 rework (4f0d140, merged):** `deploy-staging.yml` line 82 checks
  `github.event.workflow_run.head_repository.full_name == github.repository` in the `plan` job `if`; line 114 matches
  the SHA with `[[ $sha =~ ^[0-9a-f]{40}$ ]]` (whole value). The tag checks in `infra/deploy/{deploy,build-images,load-images}.sh`
  all use `[[ $tag =~ … ]]` too, with a test "tag with an embedded newline → exit 2 (whole-string match)". No change.
- T-0075 / T-0077 / T-0082 did not touch the exec-role secrets, G13 or the README apply steps → the other items open.

## Decisions (defaults taken without asking — Owner asked for speed)
1. **N1 role-passwords:** new Deny statement `NeverTheRolePasswords` (`secretsmanager:*` on
   `aws_secretsmanager_secret.db_role_passwords`) in every service execution-role policy, checked by G13. Alert: the
   existing production rule `migrator_url_read` now matches BOTH secret names (second `wildcard` entry, new template
   placeholder `role_passwords_secret_name`); rule name kept so G13, the alert target and runbook references stay
   valid — its description now names both. New module output `db_role_passwords_secret_name`.
2. **N2 / 91-m1:** two layers.
   - **G13 (h) positive form** (lesson from T-0077: deny-lists on spellings lose to indirection). Outside
     bootstrap.tf a bootstrap-only secret (literal name, `aws_secretsmanager_secret.db_role_passwords`, the outputs
     `app_secret_arns` / `db_role_passwords_secret_*` / `migrator_url_secret_name`) may appear ONLY inside a Deny
     statement, in an `outputs.tf` `value =` line, as the secrets.tf key line, or as a `*_secret_name` line of the
     production `event_pattern_vars`; every `aws_secretsmanager_secret.app` reference must be a literal key or exactly
     `[local.service_db_secret[each.key]]`. Plus the explicit check for the new Deny.
   - **tftests** (staging + production) pin the value the Allow is built from: new module output
     `execution_db_secret_keys` (= `local.service_db_secret`) must equal `{api = app/database-url, worker =
     app/worker-database-url}`. The rendered IAM JSON itself cannot be asserted offline: `aws_iam_policy_document` is
     a mocked data source in the tftests (the mock returns a fixed JSON), so the tftest checks the input map and G13 (h)
     guarantees that map is the only input.
   - Residual (written in the guard): a secret name assembled from fragments (`format`/`join`) is not seen; the IAM
     Deny statements + the production alert remain the real controls.
3. **N3 staging alert — NOT added, reason:** staging is synthetic-only (ADR-0004; G1–G3 keep real data out), so a
   read there is not a personal-data breach signal (PDPL runbook scope). Staging has no CloudTrail trail / break-glass
   layer (audit.tf and break_glass.tf are production-only by design), and the PREVENTIVE controls are identical in
   both environments because they live in the shared module (both Denies, G13, the tftests). Revisit if staging ever
   holds a non-synthetic credential or moves to the production account.
4. **91-m3 accepted:** a deploy-registered api revision could use the worker execution role (both in
   `deploy_services`). No gain: the deploy role can already register any image in the worker family, which runs with
   that role; the worker role reads only `app/worker-database-url` and is denied the migrator URL and the role
   passwords. A real fix needs either a condition tying `iam:PassRole` to the task family (IAM has none; only
   `iam:PassedToService`) or one OIDC deploy role per service — not worth it for staging. Production (T-0070) may add a
   detective rule "api family registered with a non-api execution role" if claude-security wants it.
5. **91-m2:** README step 6 sub-bullet "Apply window — execution-role rename" (only for an environment applied
   before T-0063; none exists yet): quiet window, roll api + worker right after, check one PRIMARY deployment each.

## Evidence (this session; docker, nothing applied to AWS)
- `check-guardrails.sh` on the real infra (alpine 3.22 + gawk): `guardrails: all checks passed`.
- `test-guardrails.sh`, 4 shards in parallel: **252 tests, 0 failed** (4 × "66 passed, 0 failed", incl. event patterns).
  New G13 seeds (9 fail + 1 neutral): Deny removed, Allow on role passwords, container mapped to role passwords,
  (h1) variable key, (h2) migrator key via a local into `service_db_secret`, (h3) whole map via a local,
  (h4) env policy over `module.platform.app_secret_arns`, (h5) inline `jsonencode` policy on the role-passwords
  output, (h6) role-passwords ARN in a local; neutral: one more `outputs.tf` value line → pass.
- **Old-guard proof:** origin/main `check-guardrails.sh` mounted over the new one, new test file: all 9 new seeds
  report `want exit 1, got 0` (h5 "got 1 but not from G13") → every seed is a gap the old G13 missed.
- `test-event-patterns.sh`: **49 passed, 0 failed** (+4 role-passwords cases, +2 mutants: role-passwords entry dropped,
  exact-name instead of wildcard; placeholder `role_passwords_secret_name` pinned by a production tftest assert).
- Terraform 1.13.5: `fmt -check -recursive` clean; `terraform test` staging **14 passed**, production **14 passed**.
  Mutants: `worker = "app/migrator-database-url"` in `service_db_secret` → both tftests red; role-passwords wildcard
  removed from the template → production placeholder assert red.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-11 claude-devops: claimed; #90 N1/N2 found already done; rest built, evidence above, → review
- 2026-12-11 claude-orch: merged (see PR), card → done
