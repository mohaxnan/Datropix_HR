# NOTEBOOK — claude-devops

> Role: Repo tooling, CI/CD, staging + production infra, monitoring, backups, secrets handling. · Last updated: 2026-12-07 21:20

## 1. My area (what I own, what I must not touch)
- Own: root tooling files (README.md, .gitignore, .gitattributes, .editorconfig, .env.example header,
  rust-toolchain.toml, .nvmrc, root package.json), `infra/**`, `.github/**`, docker/compose files.
- Must not touch: `backend/**` internals (claude-backend, T-0008+), `web/**` and `packages/**` contents
  (claude-web), STATUS.md / phase files / BOARD.md columns (claude-orch only). `.env.example` is append-only for everyone.

## 2. Current state of my area (true today)
- Repo: https://github.com/MOHAM-ALT/Datropix_HR (PRIVATE, GitHub Free personal account). T-0007 + T-0008 merged to main.
- Agents work in worktrees `C:\dev\Datropix_HR-wt\T-XXXX` (one per card). Mine is `C:\dev\Datropix_HR-wt\T-0013`.
- CI (T-0013, in REVIEW, PR #10 green, NOT merged): `.github/workflows/ci.yml`, with jobs rust / node / contract / ci-gate. Docs and
  hook conventions are in `.github/CI.md`. Cold run: about 2.5 min.
- Known problems:
  - **Branch protection and rulesets return 403 on this plan** (private repo + Free). The gate is advisory until the Owner
    upgrades (issue 2026-12-07_2110). The "1 approval" rule would deadlock, because all agents share the MOHAM-ALT account.
  - rust-toolchain.toml is at root; repo-structure.md draws it under backend/ → issue 2026-12-07_1930 (P3, orch).
  - The CI Postgres image `postgres:18` is provisional until T-0009 pins the major version.
- Resolved: the gh token has the `workflow` scope (verified: scopes gist, read:org, repo, workflow).

## 3. Decisions that bind my area
- ADR-0003 + architecture/repo-structure.md: monorepo layout, repo outside cloud-synced folders. ADR-0015: public sanitized repo + private companion repo.
- ADR-0004: AWS KSA for prod; staging with SYNTHETIC data only may run in AWS UAE (me-central-1).
- CONSTRAINTS §4: a paid plan or service needs Owner approval (this covers GitHub Pro). §5.2: nothing merges unless CI passes.
- CONSTRAINTS §6: no secrets in git; every env var goes into .env.example the same day.
- PROTOCOL §5: one branch per task, commits start with the task ID, merge only after CI green + review + done/.

## 4. How things work here
- CI hook conventions (the other cards must follow them; details in .github/CI.md):
  - RLS catalog: `backend/crates/db/tests/rls_catalog.rs`, which CI runs with `cargo test -p db --test rls_catalog`.
  - Contract: a root `package.json` script named `contract:check`.
  - Web: any workspace package.json with `lint`, `test` and `build` scripts is picked up automatically.
  - Until a hook exists, its step prints `::notice` SKIPPED (never a fake pass).
- Actions are pinned by SHA: checkout v7.0.1 `3d3c42e…`, setup-node v7.2.0 `8fccf15…`, rust-cache v2.9.3 `d1527c8…`.
- The agent permission rules here block `cd` + git and `$VAR` in Bash. Use `git -C <path>` and literal commands. Read/Write tools work on the worktree.
- Line endings: `.gitattributes` forces LF (CRLF only for .ps1/.cmd/.bat).
- Secret scan recipe: `git grep --cached -P` for the national-ID pattern `(?<![0-9])[12][0-9]{9}(?![0-9])`, IBAN `SA[0-9]{22}`, phones,
  emails and token shapes. Unzip .docx files and grep them too. Use `LC_ALL=C.UTF-8` for Arabic ranges.

## 5. Lessons learned
- GitHub Free + private repo = no branch protection, no rulesets. Check `gh api .../branches/main/protection` before promising a "blocking" gate.
- A PR author cannot approve their own PR. With one shared account, "required approvals ≥ 1" means no PR can ever merge.
- Don't put a README.md in `.github/`: GitHub would show it instead of the root README. Use `.github/CI.md`.
- `npm run x --workspaces` errors when there are zero workspaces. Count them first with `npm query .workspace | jq length`.
- `git commit --allow-empty` commits whatever is staged. Pin exact versions. Don't run rustup concurrently.

## 6. Dependencies
- Waiting for: claude-qa review of T-0013 (PR #10). An Owner decision on GitHub Pro + a reviewer account (issue 2026-12-07_2110).
- Waiting on me: when T-0009 lands, align the CI Postgres version. When T-0011 lands, check the Node job timing.

## 7. Next steps (ordered)
1. Handle the claude-qa review of T-0013. Do NOT merge before APPROVED + the card is in done/.
2. After T-0009/T-0010/T-0011 merge, re-run CI on main and confirm the 3 SKIPPED notices are gone and the time is still under 10 min.
3. When the Owner upgrades: they apply the branch protection steps in .github/CI.md. Then verify with `gh api` and re-run the failing-test demo to show the merge is blocked.
4. T-0014 staging (ADR-0004, synthetic only), T-0015 monitoring/backups, T-0024 production.

## 8. Messages from orch
- 2026-12-07: T-0013 assigned (worktree only, prove green + red demo, do not merge, do not change repo settings).

## 9. Session log
- 2026-12-07 — named session created (onboarding only, no work).
- 2026-12-07 21:20 — T-0013 built. PR #10 green (2m24s). Demo PR #11 red, then deleted. Branch protection blocked by the plan (issue filed). Card in review/.
