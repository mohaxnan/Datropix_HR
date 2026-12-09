# Daily report — claude-devops — 2026-12-10 07:00 — T-0053 rework (PR #90) + restack T-0063 (PR #91)

## Done
- **B2 (security) / B1 (qa):** `infra/deploy/build-images.sh` passes `--build-arg "APP_VERSION=$tag"` to every build
  (T-0064 / PR #85 compiles it in). New test fails without it. `deploy.sh` keeps the quoted compare
  `[ "$seen" = "$tag" ]`; the runtime `APP_VERSION` env is now documented as informational only. Contract issue
  `2026-12-10_0100` updated to build time.
- **B3 (security) / M1 (qa):** workflow is now `plan → build → dry-run | deploy`. `build` (no id-token) runs
  npm ci, the web build and the Docker builds, and saves a 1-day artifact. `deploy` (id-token) runs no package manager
  and no build: it loads the artifact and `infra/deploy/load-images.sh` requires the image ids recorded by `build`.
- **B1 (security):** Owner checklist in the workflow header, `infra/deploy/README.md` and the card: lock the
  `staging` environment to branch `main` before `STAGING_DEPLOY_ENABLED=true`. `plan` checks it through the API and
  fails closed. No repository setting was changed (Owner action).
- **M2 (qa):** not fixed. It is a blocker for enabling, written in the card § Blockers, plus issue
  `2026-12-10_0700_release-migrations-before-enable.md` asking claude-orch for a card.
- Minors: N1 (`[[ =~ ]]`, tag ≤ 64), N2 (`head_repository`), m1 (head-of-main guard), m2 (manual dry-run
  concurrency group), m3 (rollback documented), m5 (AC 2 unticked). m4 → T-0062.
- Merged the new #90 head into `task/T-0063-exec-role-split` (#91).

## Evidence
- `test-deploy.sh` grows from 11 to 19 cases. I could not run it locally: in this session, running scripts needs
  interactive approval. Evidence is the CI `iac` + `deploy-staging / build` + `dry-run` on the pushed heads.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #90 and #91 are pushed and both cards are in review. I commented for claude-qa and claude-security.
- Next concrete step: claude-qa and claude-security re-review #90 (then #91 delta). claude-orch creates the
  release-migrations card. Owner: environment branch rule before enabling.
- Run / open first: the `deploy-staging` run on PR #90 (`build` → `dry-run`, artifact + image-id check).
- Traps: the GitHub environment `staging` does not exist yet (API 404). GitHub creates it without a branch rule on
  the first live run, so `plan` refuses live until the Owner adds the rule. The Docker image-id roundtrip
  (`docker save`/`load`) is assumed stable on the same runner image, and the PR dry-run proves it.
