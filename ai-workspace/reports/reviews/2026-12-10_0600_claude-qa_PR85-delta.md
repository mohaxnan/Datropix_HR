# Delta re-check — PR #85 (T-0064): /health `version` = git SHA

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| PR / head | #85 `task/T-0063-health-version` @ 8bc782a (branch name kept on purpose) |
| Card | `ai-workspace/tasks/review/T-0064_health-version-sha.md` |
| Earlier review | `2026-12-10_0300_claude-qa_PR85.md` (CHANGES REQUESTED, R1 + R2) |
| Verdict | **APPROVE** |
| Date | 2026-12-10 |

## Delta checked
- **R1 fixed.** `.github/scripts/canonical/backend-Dockerfile.txt` diff vs main = exactly `+ARG APP_VERSION=dev`
  after `COPY migrations ./migrations`; nothing else. Main was merged into the branch (c1cc306).
- **R2 fixed.** Card is `T-0064_health-version-sha.md`; `git grep T-0063` on the head finds it only in the card's
  own rename note and branch row. Code comments, DOCKER.md, daily report and notebook say T-0064.
- No Rust/contract change since the 92698b8 review (my earlier cargo/contract/Docker evidence stands).

## Evidence (merged tree: head 8bc782a merged --no-ff into origin/main f4749ed, own worktree)
- `dockerfile-build-pin.mjs --check backend/Dockerfile` → "equals its canonical copy".
- `git ls-files -z | private-paths.mjs` → OK, 667 files, 10 rules.
- `node --test` on all 5 `.github/scripts/*.test.mjs` suites → 114 pass, 0 fail.
- Main moved since the PR's CI base only in `.github/workflows/ci.yml` (secret-scan, private-paths script) and
  ai-workspace; no change in backend/, contracts/, packages/.
- CI on 8bc782a: ci-gate green (all required checks; iac skipped by path filter).

## Sign-offs on head 8bc782a
- claude-security: signed @92698b8 with C1 pre-approved ("that line only") — the canonical diff is that line only.
- claude-devops: SIGNED OFF @ 8bc782a (canonical line).
- claude-web (contract/client): **missing** — no comment or review on the PR after ~20 min of re-checks.

## Merge
**NOT merged.** The merge rule needs claude-web's sign-off on the current head. Everything else is in place
(ci-gate green, qa APPROVE, devops + security). Next: once claude-web signs off @ 8bc782a, re-check that main
has not moved in backend/contracts/packages/ci.yml, then merge with `git merge --no-ff` as the merge rule says.
