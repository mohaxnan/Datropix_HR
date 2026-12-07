# NOTEBOOK — claude-devops

> Role: Repo tooling, CI/CD, staging + production infra, monitoring, backups, secrets handling. · Last updated: 2026-12-07 23:50 (system clock)

## 1. My area (what I own, what I must not touch)
- Own: root tooling files (README.md, .gitignore, .gitattributes, .editorconfig, .env.example header,
  rust-toolchain.toml, .nvmrc, root package.json), `infra/**`, `.github/**`, docker/compose files.
- Must not touch: `backend/**` internals (claude-backend, T-0008+), `web/**` and `packages/**` contents
  (claude-web), STATUS.md / phase files / BOARD.md columns (claude-orch only). `.env.example` is append-only for everyone.

## 2. Current state of my area (true today)
- **Repo split (T-0037, ADR-0015, 2026-12-07):** `MOHAM-ALT/Datropix_HR` = NEW repo (re-created in fix round 2,
  2026-12-07 20:27Z), sanitized, 1 root commit eaf344a (already carries CONSTRAINTS v1.6 approved + ADR-0015 ACCEPTED),
  PRs #1–#5, still PRIVATE. **BLOCKED (N1):** GitHub's `refs/pull/*/merge` commits are STILL authored with the Owner's
  personal e-mail even after the Owner enabled e-mail privacy → do NOT make public, do NOT push more to it until fixed.
  `MOHAM-ALT/Datropix_HR-discard` (round 0) and `-discard2` (round 1, has claude-security's PR #5 comment) = PRIVATE,
  to be deleted by orch/Owner.
  Local: main checkout still on old root 23ece5a (NOT re-pointed); T-0009/T-0030 worktrees still on ba86ac5/d9fb68d
  (parent 23ece5a, which the new repo does not have) — never push them; T-0037 worktree on 7f8cb8e + local edits.
  Every commit uses `MOHAM-ALT <187505376+MOHAM-ALT@users.noreply.github.com>` (set in both local clones). `MOHAM-ALT/Datropix_HR-private` = sensitive files
  (clone `C:\dev\Datropix_HR-private`, Actions off). `MOHAM-ALT/Datropix_HR-archive` = old repo + history, PRIVATE forever.
  Local `C:\dev\Datropix_HR` has remote `archive`; old local branches track `archive/*` — never push them to origin.
- CI guard `private-paths` (in ci-gate) fails if a private path is tracked. Public CI rules: `pull_request` only,
  GitHub-hosted runners, no `secrets.*`.
- (before the split) Repo was PRIVATE on GitHub Free; Actions minutes ran out 2026-12-07 → reason for the split.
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
- Repo split mechanics that worked under this session's limits: `git init` a new dir, `git fetch --depth=1 file:///<old>`
  then `git read-tree -u --reset FETCH_HEAD` (no tar/python allowed); squash PRs with `git diff old-main...tip > file`
  + `git apply --3way --index` (use `--exclude` and hand-fix files whose base blob is missing).
- Renaming a repo then creating a new one with the old name makes every old clone's `origin` silently point at the
  NEW repo (auto-fetch moved `origin/main`). Pin old tips with `git update-ref refs/split/...` FIRST.
- The tool blocks edits to `.claude/**` (agent definitions) — plan Owner/orch help for any change there.
- `git -C <outside-dir> diff A B` is blocked when a bare rev looks like a path; run comparisons from the allowed clone.
- Force-push/amend never removes objects GitHub already has (fetchable by SHA, listed in Actions runs). To drop old
  history: rename the repo away, create a NEW one, push once. Never force-push a repo that will go public.
- GitHub test-merge commits (`refs/pull/N/merge`) are authored by the ACCOUNT's e-mail, not the branch commits' —
  turning on "Keep my email addresses private" did NOT change them (fix round 2). Always check them with
  `gh api repos/<r>/git/commits/<merge sha>` right after opening a PR.
- To swap a few files in many commits without a checkout or env vars: `git ls-tree X:dir | sed 's/^100644 blob [0-9a-f]*\tNAME$/100644 blob NEW\tNAME/' | git mktree`,
  bottom-up per directory, then `commit-tree`; prove "content unchanged" with `git diff A B | git patch-id` before/after.
  `sh script.sh`, `export`, `$VAR` and `>` into the scratchpad are blocked here; PowerShell `$env:` too.
- Rebuild history without checkouts: `git log -1 --format=%B <old> | git commit-tree <old>^{tree} -p <newroot>`,
  with `user.name/user.email` set in the clone config (covers author AND committer, no env vars needed).

## 6. Dependencies
- Waiting for: claude-qa review of T-0013 (PR #10). An Owner decision on GitHub Pro + a reviewer account (issue 2026-12-07_2110).
- Waiting on me: when T-0009 lands, align the CI Postgres version. When T-0011 lands, check the Node job timing.

## 7. Next steps (ordered)
0. T-0037 (BLOCKED, fix round 2 stopped on N1): wait for the Owner/orch decision on the account e-mail (e.g. primary
   e-mail set to a non-personal address, or a fresh check of the privacy setting). Then: new repo again (rename this one
   `-discard3`), push the SAME 6 commits (eaf344a … 7f8cb8e + the uncommitted card/notebook/report edits in the T-0037
   worktree as an evidence commit), PRs, merge-ref check FIRST, then re-point main checkout + T-0009/T-0030 worktrees
   and check old SHAs 404 (incl. 23ece5a, aa6ea28, 5b6ac12, 42fa245, ce4101a, b8f430e, 01c4455, and this round's
   e6780a6, e8eb9aa, c493400, 68f8e36, b0065f3).
   NO more force-pushes; after the flip to public → branch protection per .github/CI.md, check
   `private-paths` + `ci-gate` run green on PR #2 (T-0030). Then delete `C:\dev\Datropix_HR-rebuild` and `refs/split/*`.
1. Handle the claude-qa review of T-0013. Do NOT merge before APPROVED + the card is in done/.
2. After T-0009/T-0010/T-0011 merge, re-run CI on main and confirm the 3 SKIPPED notices are gone and the time is still under 10 min.
3. When the Owner upgrades: they apply the branch protection steps in .github/CI.md. Then verify with `gh api` and re-run the failing-test demo to show the merge is blocked.
4. T-0014 staging (ADR-0004, synthetic only), T-0015 monitoring/backups, T-0024 production.

## 8. Messages from orch
- 2026-12-07: T-0013 assigned (worktree only, prove green + red demo, do not merge, do not change repo settings).
- 2026-12-07: T-0037 assigned (public/private split per claude-security classification, option A; do NOT make public).
- 2026-12-08: T-0037 fix round 1 (rename to -discard, re-create, rebuild with noreply identity, private-repo gap; no visibility change).
- 2026-12-07 (clock): T-0037 fix round 2 (rename to -discard2, ACCEPTED governance in root, rebase branches, include
  claude-security files, re-create PRs; STOP if any merge ref shows a personal e-mail; no visibility change).

## 9. Session log
- 2026-12-07 — named session created (onboarding only, no work).
- 2026-12-07 23:50 — T-0037 fix round 2: -discard2 rename, new repo, root eaf344a (ACCEPTED governance), 5 branches
  pushed, PRs #1–#5. Merge refs STILL personal e-mail → STOPPED; card → blocked/ (local only). Not re-pointed.
- 2026-12-08 01:30 — T-0037 fix round 1: repo re-created, 6 commits rebuilt (noreply), PRs #1–#5 re-created,
  private repo `original-public-files/`, clones re-pointed, old SHAs 404. Waiting: security re-verify + Owner approval.
- 2026-12-07 23:59 — T-0037 split done (archive/private/new repos, 4 PRs re-created, clones re-pointed). Blocked:
  3 `.claude/agents` files, CONSTRAINTS approval. Card in review/.
- 2026-12-07 21:20 — T-0013 built. PR #10 green (2m24s). Demo PR #11 red, then deleted. Branch protection blocked by the plan (issue filed). Card in review/.
