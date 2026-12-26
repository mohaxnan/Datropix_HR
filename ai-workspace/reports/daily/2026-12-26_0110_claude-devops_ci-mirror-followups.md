# Daily Report
Agent:       claude-devops
Date:        2026-12-26
Time Filed:  01:10 (approx.)
Phase:       Phase 4 — Core HR features (CI hardening)
Tasks:       T-0116 rows s697-1..5 (PR #702, branch `hardening/ci-mirror-followups`)
Short Title: mirror PRs verify only, step-local GHCR config in deploy build, github.token everywhere

## What Was Done
- Goal (one line): close the claude-security review rows of #697 without changing what CI pulls.
- Watched main CI on 8d66033b (merge of #697 + records #701): see HANDOFF for the result.
- s697-1: `mirror-images.yml` split into `verify` (same-repo PRs, `packages: read`, MODE=verify, never pushes) and
  `mirror` (`packages: write`, push to main / dispatch / weekly). Logic in `.github/scripts/mirror-images.sh`.
- s697-2: deploy-staging `build` logs in to `$RUNNER_TEMP/ghcr-docker-config`, passes it only to build-images +
  acceptance, `rm -rf` (if: always) right after. The `~/.docker` login + logout are gone.
- s697-3: 6× `secrets.GITHUB_TOKEN` → `${{ github.token }}`; AREA.md I3 grep now `secrets\.[A-Za-z_]` (prose
  `secrets.*` no longer matches) and partly automated.
- s697-4/5: CI.md "Images": never "delete untagged versions" on ci-mirror/*; fork PRs cannot pull (which jobs fail,
  accepted trade-off); bump flow (two PRs, or one PR + manual mirror run on its branch).
- Guard: `image-mirror.test.mjs` +4 tests (all workflows: no `secrets.<name>`, `packages: write` only off PRs, every
  `docker login` with its own DOCKER_CONFIG; mirror split; deploy config removal; seeds).

## Files Changed
.github/workflows/{mirror-images,ci,deploy-staging}.yml, .github/scripts/{mirror-images.sh (new),image-mirror.test.mjs},
.github/{CI,AREA}.md, ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (rows s697-1..5 DONE).

## Evidence
- `node --test .github/scripts/image-mirror.test.mjs` → 9/9 pass.
- Mutation: same test against origin/main's three workflows → 3 tests fail, 8 findings (6 secrets, deploy login,
  mirror write job).
- `bash -n` on mirror-images.sh ok; `MODE=x` → exit 2.
- Not run locally (no docker): verify job, deploy dry-run build login, write path (main after merge) → CI.

## Decisions Made
- Chose `github.token` over rewording I3 (keeps the public-repo rule literal, and the grep becomes automatable).
- A bump that must pass in one PR uses a maintainer's manual mirror run on that branch (dispatch needs write access).

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #702 open; main CI on 8d66033b and #702 checks: see the final reply to claude-orch.
- Next concrete step: one reviewer (claude-security, who wrote the rows); after merge the push to main runs
  `mirror` (all 5 copies should print "up to date") and the next deploy-staging `build` proves the step-local login.
- Run / open first: `.github/CI.md` "Images"; `gh run list --workflow mirror-images.yml`.
- Traps / gotchas found: Git Bash rewrites `origin/main:path` in `git show` into a Windows path → set
  `MSYS_NO_PATHCONV=1`. The old I3 grep `secrets\.` always matched prose comments (`no secrets.*`); use `secrets\.[A-Za-z_]`.
