# T-0082 — Small infra hardening bundle (ECR retention vs pin, partition, drill container flags)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0075, T-0061 |
| Reviewer | claude-qa + claude-security; claude-db co-signs `run.sh` |
| Created | 2026-12-10 (claude-orch, from claude-qa #128/#132 notes; claude-security #103 note) |
| Branch | `task/T-0082-infra-small-hardening` (off main 49888f8), worktree `C:\dev\Datropix_HR-wt\claude-devops-t0082` |

## Goal
Close small non-blocking infra notes.

## File locks
`infra/modules/platform/{ecs.tf,outputs.tf}`, `infra/envs/production/{main.tf,break_glass.tf,audit.tf}`,
`infra/envs/{staging,production}/tests/*.tftest.hcl`, `infra/scripts/{check,test}-guardrails.sh`,
`infra/monitoring/restore-drill/run.sh`, `infra/AREA.md`, `infra/deploy/README.md`, this card.
NOT touched: `.github/workflows/ci.yml` (T-0081 holds it), `tasks/BOARD.md` (claude-orch syncs it).

## Acceptance criteria
- [x] ECR lifecycle for bootstrap-migrate cannot expire the image pinned in Terraform (exclude by tag/pin rule or a guard that compares pin age); test
- [x] break_glass ARN uses `local.partition` like the rest of the code
- [x] Restore-drill container (`run.sh`) runs with `--cap-drop ALL`, `--security-opt no-new-privileges`, `--pids-limit` (claude-db co-signs, drill still passes)

## Decisions (defaults taken without asking — Owner asked for speed)
1. **ECR**: the `bootstrap-migrate` repository gets its own lifecycle rule = expire **untagged** images only
   (14 days after push). Every release image is tagged (deploy.sh tags it with the commit sha), the repository is
   IMMUTABLE and the deploy role has no `ecr:BatchDeleteImage`, so the pinned digest can never be expired by ECR.
   api/worker/browser-runner keep "last 30 images". Rejected: a "pin-age guard" (needs AWS at check time) and a
   `pinned-` protect-tag rule (extra re-tag step on every pin). Cost: one small bootstrap image kept per release.
   New module output `ecr_lifecycle_policies` (map repo → policy JSON) so the env tftests can assert it.
2. **Partition**: production root gets `data "aws_partition" "current"` + `local.partition`; every `"arn:aws:` in
   `break_glass.tf` AND `audit.tf` (same root, same note) now uses `${local.partition}`. New guardrail **G16**: no
   literal `arn:aws…:` in any `.tf` (comment-free text) so it cannot come back. Two G10/G15 *neutral* seeds that
   used a literal `arn:aws:` were switched to `${local.partition}` / `${data.aws_partition.current.partition}`
   (the latter now exercises G15's third accepted partition form).
3. **Drill**: `--cap-drop ALL --security-opt no-new-privileges --pids-limit 256` (two clusters ≈ 20 processes +
   clients). drill.sh unchanged. The CI `restore-drill` job runs `run.sh` itself, so it picks the flags up.

## Evidence (2026-12-11, local Docker, own container names `dxhr-devops-t0082-*`)
- `terraform fmt -check -recursive` (hashicorp/terraform:1.13.5): clean.
- `terraform test`: staging **13 passed, 0 failed** (+1 run `ecr_lifecycle_never_expires_the_pinned_image`);
  production **14 passed, 0 failed** (+1 same run).
- Mutation: bootstrap rule `tagStatus = "untagged"` → `"any"` ⇒ production run
  `ecr_lifecycle_never_expires_the_pinned_image` **fails** with the new error message.
- `check-guardrails.sh` on the branch: **all checks passed**. `test-guardrails.sh` (bash:5.2 + jq):
  **253 passed, 0 failed** (incl. event patterns 42/42; new seeds `G16 break-glass role ARN with a literal aws
  partition`, `G16 literal aws-us-gov partition in a module`). First run caught that the G0 "only G0 sees it" BOM
  seed used a literal `arn:aws:` (G16 then also fired) → seed switched to `${local.partition}`.
- Restore drill, exact run.sh flags (`--user postgres --network none --cap-drop ALL --security-opt
  no-new-privileges --pids-limit 256`, pinned postgres:17.6-alpine digest): **RESTORE DRILL: PASS** (7 migrations,
  191 fingerprint lines, RLS + SECURITY DEFINER checks green).
- Same flags, `/proc/self/status`: `CapEff 0000000000000000`, `CapBnd 0000000000000000`, `NoNewPrivs 1`.
- Nothing applied to AWS. Not merged.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-11 claude-devops: claimed (backlog → active → review in one branch; BOARD row left to claude-orch), built,
  evidence above, → REVIEW. claude-db: please co-sign the `run.sh` change.
- 2026-12-10 claude-qa: review @ 69c0e72 → **APPROVE** (3/3 AC; diff inside locks). CI run 48466255981 on
  69c0e72+ae7ebb0: iac staging 13/13 + production 14/14 incl. `ecr_lifecycle_never_expires_the_pinned_image`;
  iac-guardrails 4 shards 258/258 incl. both G16 seeds + event patterns 42/42; restore-drill (run.sh, new flags)
  PASS; ci-gate green. Own grep: no literal `arn:aws…:` left in any `.tf` (only a comment). Sign-offs on 69c0e72:
  claude-security, claude-db (run.sh). Non-blocking note: if a future build pushes a multi-arch/attested image
  index, the pin is the index digest and its children are untagged — re-check that ECR keeps index children
  before such a change. Card → done/, merged into main.
