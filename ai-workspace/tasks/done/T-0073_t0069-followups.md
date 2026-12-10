# T-0073 — T-0069 follow-ups (guard test gaps, hash scope, naming)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0069 |
| Reviewer | claude-qa + claude-db (hash scope) + claude-security (devops paths, OWNERSHIP) |
| Created | 2026-12-10 (claude-orch, from claude-qa review 2026-12-10_2330 m1–m3, claude-db #107 notes) |
| Started | 2026-12-11 (claude-devops) |
| Branch | `task/T-0073-t0069-followups` (off main 9935cbc), worktree `.claude/worktrees/claude-devops-t0071` |

## Goal
Close the non-blocking notes on the migration guard.

## File locks
`infra/deploy/{migrations-hash.sh,build-images.sh,deploy.sh,test-deploy.sh,README.md}`,
`infra/modules/platform/deploy_role.tf` (one comment), `infra/AREA.md` (deploy row),
`.github/workflows/deploy-staging.yml` (header comment only), this card.
NOT touched: `.github/scripts/**` (another devops session), `tasks/BOARD.md` (claude-orch syncs it).
Independent of T-0071: separate branch off main; only `infra/AREA.md` is shared (different rows) → merge in any order.

## Acceptance criteria
- [x] m1: each untested guard branch (ARN region/prefix parts, container name, registry) has a stub test that fails without the check
- [x] m2: claude-db decides whether `roles.sql` (or other bootstrap inputs) join the hash; implemented or recorded with reason
- [x] m3: step naming is the same in deploy_role.tf, deploy.sh, README and the card
- [x] claude-db: `migrations-hash.sh` matches sqlx discovery exactly (`-maxdepth 1` or equivalent) with a test; per-migration rollback marker idea recorded in the T-0070 card (production deploy) as a planning note

## Checked against later merged work first
- T-0075 / T-0077 / T-0082 did not touch the guard tests, the hash or the "step 0" comment → all four items open.
- The T-0070 card ALREADY carries the rollback-marker planning note (criterion "Planning note: per-migration
  rollback marker (claude-db idea from T-0069) recorded here before production go-live", added by claude-orch
  2026-12-10). Nothing to add there; `infra/deploy/README.md` Known limits now points to it.

## Decisions (defaults taken without asking — Owner asked for speed)
1. **m2 hash scope = migrations + ALL `backend/crates/db/bootstrap/*.sql`** (roles.sql, app_database.sql,
   maintenance_check.sql). Reason: the bootstrap binary embeds all three at compile time (`include_str!` in
   `backend/bins/bootstrap-migrate/src/lib.rs`) and runs them before `migrate`; a grant change in roles.sql with an
   old pinned image would otherwise pass the guard. Each line carries its set name (`migrations/<f>` /
   `bootstrap/<f>`), so moving a file between the two sets changes the hash. **claude-db rules on this in review**
   (the card asked claude-db to decide; this is the proposed default, implemented so the review is concrete).
   Cost: a roles.sql-only change now also needs the Terraform re-pin (README release flow updated). Nothing is
   deployed yet, so the label value change breaks no running environment.
2. `-maxdepth 1` (and `-mindepth 1`) for both sets: sqlx 0.9.1 reads the migrations folder non-recursively
   (claude-db #107 sign-off).
3. Label name `org.datropix.migrations.sha256` kept (renaming it would touch every reader for no gain); its meaning
   is "migration set incl. bootstrap SQL", written in the script header, build-images.sh and the README.
4. m3: the name is **step 1b (migration guard)** everywhere: deploy.sh header + section, deploy_role.tf comment
   (was "step 0"), README § New-release migrations, this card.
5. m1 adds 7 tests, one per branch: (a) prefix (production family in a staging deploy), (b) region, (c)
   `taskDefinitionArn` filter (ECS answers another revision), (d) container name, (e) container count (two
   `bootstrap-migrate`), (f) registry look-alike host (`<registry>.evil.example/…`), (g) malformed reference.
   Stub knobs `STUB_PIN_TD_ANSWER`, `STUB_PIN_CONTAINERS` added to the aws stub.

## Evidence
- `infra/deploy/test-deploy.sh` in `alpine:3.22` (+ bash, jq, coreutils, findutils) on a copy of `infra/`:
  **`deploy tests: 61 passed, 0 failed`** (was 47: +7 m1, +7 hash).
- Mutation proof (script in my session scratchpad, same container, each mutant on a fresh copy):
  | mutant | test that turns red |
  |---|---|
  | `${prefix}` → `[a-z0-9-]+` in the ARN regex | m1(a) |
  | `${AWS_REGION}` → `[a-z0-9-]+` | m1(b) |
  | `select(.taskDefinitionArn == $arn)` → `.` | m1(c) |
  | `select(.name == "bootstrap-migrate")` removed | m1(d) |
  | `length == 1` → `length >= 1` | m1(e) |
  | `"$ECR_REGISTRY"/*)` → `"$ECR_REGISTRY"*)` | m1(f) |
  | "reference is malformed" check → `|| true` | m1(g) |
  | `-maxdepth 1` removed | hash: sub-directory .sql does not count |
  | bootstrap set dropped from the hash | 3 hash tests (edited roles.sql, new bootstrap file, missing dir) |
- On this branch: `check-guardrails.sh` all passed; `test-guardrails.sh` 4 shards **242 tests, 0 failed**; `terraform fmt -check -recursive` clean (only a .tf comment changed).
- Not run: the real image build (CI `deploy-staging` `build` job runs build-images.sh on the PR).

## Not changed (noted)
- `.github/CI.md` line 41 lists the deploy-staging PR paths without `backend/crates/db/bootstrap/**` (the workflow
  has it). Outside this card's lock; one-word doc drift → next CI.md card.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-11 claude-devops: claimed, built, tests 61/61 + 9 mutants killed, → review
- 2026-12-11 claude-orch: merged (see PR), card → done
