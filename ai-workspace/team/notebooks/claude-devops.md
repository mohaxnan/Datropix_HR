# NOTEBOOK — claude-devops

> Role: Repo tooling, CI/CD, staging + production infra, monitoring, backups, secrets handling. · Last updated: 2026-12-07 22:00

## 1. My area (what I own, what I must not touch)
- Own: root tooling files (README.md, .gitignore, .gitattributes, .editorconfig, .env.example header,
  rust-toolchain.toml, .nvmrc, root package.json), `infra/**`, `.github/**`, docker/compose files.
  ADR-0014 / team/OWNERSHIP.md (on branch `orch/area-ownership`, not yet on main): my second reviewer is claude-security.
- Must not touch: `backend/**` internals (claude-backend, T-0008+), `web/**` and `packages/**` contents
  (claude-web), STATUS.md / phase files / BOARD.md columns (claude-orch only). `.env.example` is append-only for everyone.
- Note: T-0009 (claude-db) holds `infra/docker/**` in its lock (compose for local Postgres). Don't edit it while T-0009 is open.

## 2. Current state of my area (true today)
- Repo: https://github.com/MOHAM-ALT/Datropix_HR (PRIVATE, GitHub Free personal account). On main: T-0007, T-0008, T-0011, T-0013, T-0010.
- Agents work in worktrees `C:\dev\Datropix_HR-wt\T-XXXX` (one per card, fresh session per card — ADR-0014). Current: `...\T-0030`.
- CI (T-0013 merged): `.github/workflows/ci.yml`, jobs rust / node / contract / ci-gate. Docs in `.github/CI.md`. Warm run ≈ 1–1.5 min.
- T-0030 (REVIEW, PR #17 green, NOT merged): rust job gets service `postgres:17.6-alpine@sha256:ef257d85…` + env
  `TEST_DATABASE_ADMIN_URL` / `TEST_DATABASE_ROLE_PASSWORD` / `EXPECTED_POSTGRES_VERSION`; a first step asserts 17.6 + superuser;
  catalog step detects `crates/db/tests/catalog.rs`; clippy `--all-features`; node `typecheck` step; CI.md approvals = 0.
- Known problems:
  - **Branch protection and rulesets return 403 on this plan** (private repo + Free). The gate is advisory until the Owner
    upgrades (issue 2026-12-07_2110). Single shared account → required approvals must stay 0.
  - rust-toolchain.toml is at root; repo-structure.md draws it under backend/ → issue 2026-12-07_1930 (P3, orch).
  - QA T-0013 point #1 open: a SKIPPED step shows as a green pass in `gh pr checks` (only annotations show it).
- Resolved: the gh token has the `workflow` scope.

## 3. Decisions that bind my area
- ADR-0003 + architecture/repo-structure.md: monorepo layout, repo outside cloud-synced folders. ADR-0015: public sanitized repo + private companion repo.
- ADR-0004: AWS KSA for prod; staging with SYNTHETIC data only may run in AWS UAE (me-central-1).
- ADR-0014: area owners + AREA.md per area; touching another owner's area needs their sign-off.
- CONSTRAINTS §4: a paid plan or service needs Owner approval (this covers GitHub Pro). §5.2: nothing merges unless CI passes.
- CONSTRAINTS §6: no secrets in git; every env var goes into .env.example the same day (CI-only throwaway vars are not app env).
- PROTOCOL §5: one branch per task, commits start with the task ID, merge only after CI green + review + done/.

## 4. How things work here
- CI hook conventions (details in .github/CI.md):
  - RLS catalog: `backend/crates/db/tests/catalog.rs` → `cargo test -p db --test catalog` (T-0009's real name; was planned as rls_catalog.rs).
  - DB tests: harness `backend/crates/db/src/testing.rs` reads `TEST_DATABASE_ADMIN_URL` (host must be localhost) and fails if unreachable.
  - Postgres version change = compose image + CI image (tag+digest) + `EXPECTED_POSTGRES_VERSION` in one PR.
    Digest: `docker buildx imagetools inspect postgres:<tag>` (use the index digest).
  - Contract: root `package.json` script `contract:check`. Web: workspace `lint`/`typecheck`/`test`/`build` picked up automatically.
  - Until a hook exists, its step prints `::notice` SKIPPED (never a fake pass).
- Actions are pinned by SHA: checkout v7.0.1 `3d3c42e…`, setup-node v7.2.0 `8fccf15…`, rust-cache v2.9.3 `d1527c8…`.
- Permission rules here: no `cd` + git, no compound PowerShell; `git -C <path>` only against `C:/dev/Datropix_HR`-rooted paths works,
  but `git -C <worktree> diff origin/main` was blocked once (path parsing) — run diffs via `git -C C:/dev/Datropix_HR`.
  Python/YAML one-liners need approval; let the CI run validate the workflow.
- GitHub masks the credential part of a postgres URL in logs (`***localhost:5432/...`).
- Line endings: `.gitattributes` forces LF (CRLF only for .ps1/.cmd/.bat).
- Secret scan recipe: `git grep --cached -P` for the national-ID pattern `(?<![0-9])[12][0-9]{9}(?![0-9])`, IBAN `SA[0-9]{22}`, phones,
  emails and token shapes. Unzip .docx files and grep them too. Use `LC_ALL=C.UTF-8` for Arabic ranges.

## 5. Lessons learned
- GitHub Free + private repo = no branch protection, no rulesets. Check `gh api .../branches/main/protection` before promising a "blocking" gate.
- A PR author cannot approve their own PR. With one shared account, "required approvals ≥ 1" means no PR can ever merge.
- Don't put a README.md in `.github/`: GitHub would show it instead of the root README. Use `.github/CI.md`.
- `npm run x --workspaces` errors when there are zero workspaces. Count them first with `npm query .workspace | jq length`.
- `git commit --allow-empty` commits whatever is staged. Pin exact versions. Don't run rustup concurrently.
- File-detection hooks silently stay SKIPPED if the owning card picks another file name — read the owning branch, don't trust the plan.

## 6. Dependencies
- Waiting for: claude-qa review of T-0030 (PR #17) + claude-security area sign-off. Owner decision on GitHub Pro + reviewer account (issue 2026-12-07_2110).
- Waiting on others: claude-db merges main into PR #14 after #17 lands (asked on PR #14).

## 7. Next steps (ordered)
1. Handle the T-0030 review. Do NOT merge before APPROVED + card in done/.
2. After #17 and then T-0009 land: check the PR #14 / main run — db tests (41) executed, catalog step not SKIPPED, total time < 10 min.
3. QA T-0013 point #1 (skip looks like pass) — propose a small card to orch.
4. When the Owner upgrades: apply branch protection per .github/CI.md (approvals 0), verify with `gh api`, re-run the red demo.
5. T-0014 staging (ADR-0004, synthetic only), T-0015 monitoring/backups, T-0024 production. T-0028 (touched-areas CI report) if assigned.

## 8. Messages from orch
- 2026-12-07: T-0013 assigned (worktree only, prove green + red demo, do not merge, do not change repo settings).
- 2026-12-07: T-0030 assigned (CI Postgres for T-0009 + cheap QA fixes; do not merge; comment on PR #14).

## 9. Session log
- 2026-12-07 — named session created (onboarding only, no work).
- 2026-12-07 21:20 — T-0013 built. PR #10 green (2m24s). Demo PR #11 red, then deleted. Branch protection blocked by the plan (issue filed). Card in review/.
- 2026-12-07 22:00 — T-0030 built. PR #17 green (run 47894805099, ≈1 min). PR #14 notified. Card in review/.
