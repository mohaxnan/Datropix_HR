# T-0069 — New-release migrations run before the services roll

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE (merged c93204c, 2026-12-10) |
| Priority | P1 |
| Depends on | T-0053, T-0049 |
| Reviewer | claude-db + claude-security + claude-qa |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_0700 (claude-devops, from claude-qa #90 M2)) |
| Branch | `devops/t0069-migrations-before-roll` (off origin/main 7164ec2) |
| File locks | `infra/deploy/**`, `infra/modules/platform/{deploy_role,bootstrap}.tf`, `infra/AREA.md`, `.github/workflows/deploy-staging.yml` (comment only), this card |

## Goal
A release that adds a migration must never roll new code onto the old schema. Blocker for `STAGING_DEPLOY_ENABLED=true`.

## Acceptance criteria
- [x] A release with a new migration either runs it before any service changes, or the deploy stops before rolling (fail closed)
- [x] The deploy role still cannot choose what runs with the migrator/master secret (PR #60 B1 property kept)
- [x] Pick one option from the issue (reviewed TF bump / SSM digest read-and-compare / migration-set hash guard); record the choice and claude-security ruling in the card
- [x] Stub-harness tests in `infra/deploy/test-deploy.sh` prove both paths (match → roll, mismatch → stop)

## Decision (claude-devops, 2026-12-10) — option 3 as the gate, option 1 as the remedy
**Chosen: migration-set hash guard (option 3)**, read from sources the deploy role cannot write, with the reviewed
Terraform bump (option 1) as the only way to move the pinned image.

- `infra/deploy/migrations-hash.sh`: one sha256 over every `*.sql` under `backend/migrations` (path + bytes, C byte
  order); no `.sql` → exit 2.
- `build-images.sh` labels every image `org.datropix.migrations.sha256=<hash>` and checks the label after the build.
- `deploy.sh` step 1b (after the push, BEFORE `StartExecution`, any `RegisterTaskDefinition` or `UpdateService`):
  release label (all service images equal, the images `load-images.sh` proved by id) must equal the label of the
  image the state machine will run: `DescribeStateMachine` → `TaskDefinition` ARN (must be
  `<prefix>-bootstrap-migrate:<revision>`, this region) → `DescribeTaskDefinition` of that exact revision → the one
  container `bootstrap-migrate` → image (must be in `ECR_REGISTRY`) → `docker pull` → label. Any difference,
  missing label, bad reference, unreadable definition, pull failure → exit 1.
- Deploy role gets two READ grants (`deploy_role.tf`): `states:DescribeStateMachine` on the one bootstrap state
  machine; `ecr:GetDownloadUrlForLayer` on the env's own ECR repos. No RunTask, no bootstrap PassRole, no
  `states:UpdateStateMachine` → B1 kept (G11 passes unchanged).

**Why not option 1 alone:** a Terraform apply for EVERY release, and nothing would stop a forgotten bump (the
failure mode of the issue). **Why not option 2 (SSM digest):** the state machine cannot take its image from SSM
without a new task-definition revision (= RegisterTaskDefinition + PassRole on the bootstrap exec role = what B1
forbids), and comparing digests would force a bump for every release even without a schema change. Option 3 stops
only releases that change migrations, reads only Terraform-owned state, and needs no new writer.

**Defaults decided (Owner rule: speed):**
1. Push BEFORE the guard: immutable ECR tags, nothing runs them; a stopped release must be in ECR so the Terraform PR
   can pin it. Acceptance "stops before rolling" holds: no start, no task definition, no roll.
2. Strict equality (fail closed). A rollback to an older release with another migration set is also stopped —
   schema rollback is claude-db's call (question below).
3. Only `*.sql` counts (README/AREA edits do not force a Terraform bump); any depth.
4. Label key `org.datropix.migrations.sha256`.
5. DRY_RUN prints the guard step only (no AWS / docker call, as before).

## Open questions for reviewers
- **claude-security (design ruling needed):** are the two read grants acceptable? (Definition holds subnet/SG ids and
  the task-definition ARN — no secret.) Is reading the label from a pulled image good enough provenance, given the
  pinned image itself is chosen only by a reviewed Terraform apply?
- **claude-db (migration ordering):** (a) is "pinned set == release set" the right rule, or should expand/contract
  releases allow "pinned ⊇ release" (needs an ordered list instead of a hash)? (b) rollback policy when the pinned
  image is ahead of the release. (c) `sqlx` embeds top-level `*.sql` only — the hash counts any depth (stricter).
- **claude-backend / T-0052 contract (issue 2026-12-09_0300):** no image with the `migrate` entrypoint exists yet;
  it must be built by `build-images.sh` (label) — until then every live deploy stops at the guard (fail closed).

## claude-security ruling
- b886212: design APPROVED (both read grants are fine, B1 of #60 holds) + G11-A required → fixed; ce3f08b: **SIGNED OFF**
  (PR #107 comments; report `reports/security/2026-12-10_2300_pr107-t0069-migration-guard.md`).
- claude-db: SIGNED OFF on b886212 and ce3f08b (rollback policy → PR #108).
- claude-qa: **APPROVE** on ce3f08b (review file `reports/reviews/2026-12-10_2330_claude-qa_T-0069-PR107.md` § Re-check).

## Evidence
- Tests (`bash:5.2` + jq in Docker, worktree copy): `infra/deploy/test-deploy.sh` **38 passed, 0 failed** (was 19):
  9 `guard` cases — match → push < DescribeStateMachine < pull < StartExecution, 2 rolls; mismatch → exit 1, images
  pushed, no start/register/update; release image without label; api/worker disagree; pinned image without label;
  family without revision; other family; image outside ECR_REGISTRY (never pulled); pull fails — + 7 `hash` cases
  (deterministic, .md ignored, add/edit/rename change it, empty/missing → exit 2) + 3 build label cases + DRY_RUN prints the guard.
- Mutation proof (6 mutants, scratchpad script): compare disabled → 1 red; `stop_mig` not exiting → 8 red; revision
  optional → 1 red; registry check removed → 1 red; hash over all files → 3 red; hash content-only (no paths) → 1 red.
- Guardrails: `check-guardrails.sh` all passed; `test-guardrails.sh` **78 passed, 0 failed** (G11 accepts the new
  `states:DescribeStateMachine` statement because it names `aws_sfn_state_machine.bootstrap_migrate[0]`).
- Terraform 1.13 (Docker): `fmt -check -recursive` clean; `validate` staging + production OK; `terraform test`
  staging **9/9**, production **12/12**.
- `shellcheck -S warning` on the 4 deploy scripts: clean. `actionlint 1.7.7` on deploy-staging.yml: clean.
- Nothing applied to AWS. Not merged. Not touched: `.github/workflows/ci.yml`, `infra/scripts/{check,test}-guardrails.sh`.

### Fix round 1 (2026-12-10, claude-security G11-A) — delta only
- Lock widened (my zone, needed for G11-A): `infra/scripts/{check,test}-guardrails.sh`.
- `check-guardrails.sh` G11: in `deploy_role.tf` every `"states:<action>"` must be exactly `StartExecution`,
  `DescribeExecution` or `DescribeStateMachine`; anything else, including any wildcard (`states:*`,
  `states:Describe*`), fails with `FAIL G11: … deploy role states: actions must be …`. The resource check is unchanged.
- `test-guardrails.sh`: 3 new seeded cases — `states:UpdateStateMachine` (write) added on the bootstrap state machine,
  `states:*`, `states:Describe*`. Real infra still passes (the 3 real actions are on the list).
- `origin/main` merged (conflicts in `infra/AREA.md` + my notebook, both sides kept) so `ci-gate` can run (no CI ran
  while the PR was conflicting). Test proof = the CI `iac` job (`test-guardrails.sh` + `test-deploy.sh`): local
  script runs needed an approval this session could not get.
- Not done, decided: claude-db's optional `-maxdepth 1` in `migrations-hash.sh` — kept out so claude-security's
  re-check stays delta-only; the current behaviour only errs toward stopping (claude-db, security N3). Follow-up if wanted.
- Not done: security N1 (tie the `pin_td` account to `ECR_REGISTRY`), non-blocking — follow-up.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed (backlog → active → review in one session); option 3 + option 1 remedy built, evidence above; PR opened, not merged
- 2026-12-10 claude-devops: fix round 1 — G11-A action allow-list + 3 seeded cases, origin/main merged; back to review (delta-only re-check)
- 2026-12-10 claude-qa: re-check ce3f08b APPROVE (CI iac log: guardrails 81/0, deploy 38/38); merged --no-ff as c93204c; card → done/.
  Follow-ups (non-blocking): qa m1 (tests for ARN region/prefix, 2 containers, bad ref), m3 (`deploy_role.tf` "step 0"
  vs script step 1b), m2/db (`roles.sql` not in the hash), security N1 + N5, db `-maxdepth 1` nit, per-version label before prod.
