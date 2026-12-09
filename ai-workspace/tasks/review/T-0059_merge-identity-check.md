# T-0059 — Merge identity check: commit e-mails must be noreply

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P3 |
| Depends on | T-0013 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md (`.github/**` → claude-security) |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |
| Branch | `devops/t0059-merge-identity`, **stacked on** `devops/t0068-cargo-deny` (both edit ci.yml / CI.md / AREA.md). Merge T-0068 first, then this PR retargets to main |

## Goal
Stop personal e-mail addresses entering the public history (F1, optional).

## File locks
`.github/workflows/ci.yml`, `.github/CI.md`, `.github/AREA.md`, `.github/scripts/commit-identity{,.test}.mjs`, this
card, my notebook + daily report. Private repo: `ai-workspace/reports/security/2026-12-10_1300_T-0059-personal-email-in-main-history.md`.

## Acceptance criteria
- [x] CI fails when a PR commit author/committer e-mail is not a GitHub noreply address (allow-list for noreply@github.com committer)
- [x] A check on `push` to main fails or alerts on a non-noreply author or committer (merge commits are created by GitHub at merge time, so the PR check never sees them)
- [x] Owner checklist item: "Keep my email addresses private" + "Block command line pushes that expose my email" on the merging account — `.github/CI.md` "Owner actions" (the Owner must tick it; agents cannot see account settings)
- [x] A seeded commit with a non-noreply address proves the check goes red
- [x] Documented how GitHub web merges pick the e-mail and what the Owner setting must be — `.github/CI.md` "Commit identity"

## Decisions (defaults taken for speed)
1. One job `commit-identity` (always runs, in `ci-gate`), script `.github/scripts/commit-identity.mjs` (node, no
   dependency). PR: `HEAD^1..HEAD^2`; push to main: `before..after` (empty allowed; unknown/zero base → head commit
   only + warning); manual: the checked-out commit.
2. Allowed: `<digits>+<login>@users.noreply.github.com`, old `<login>@users.noreply.github.com`, `[bot]` logins;
   login rules as GitHub (alnum + single inner hyphens, ≤ 39). `noreply@github.com` only as **committer**.
3. `git log --no-mailmap`: a committed `.mailmap` cannot launder an address.
4. **Redacted output** (`j***@e***.com`): a public CI log must not re-publish the address it caught.
5. Push check = **alert, not block** (red main + GitHub notification); old history is not re-checked on each push
   (else main is red forever) — see the finding below.
6. Seeded proof inside the unit tests (temp repo, RFC 2606 example addresses), not a throwaway PR: same proof on
   every CI run, no extra PR noise.

## Finding (important, detail PRIVATE)
Public `main` ALREADY contains a personal (non-noreply) author address on **56 web-UI merge commits**
(PR #2 … #59, 2026-12-08/09; committer `noreply@github.com`). Merges after #59 are clean (185 commits checked).
Address, commit list and options (accept + settings vs history rewrite) are only in the private repo:
`ai-workspace/reports/security/2026-12-10_1300_T-0059-personal-email-in-main-history.md` → **Owner decision via
claude-orch, claude-security to advise.**

## Evidence
- `node --test .github/scripts/commit-identity.test.mjs` (Docker `node:latest`): **7/7 pass** — noreply forms, 16
  rejected look-alikes (incl. `noreply@github.com` as author, `users.noreply.github.com.example.com`, bad logins,
  40-char login, newline), web-flow committer rule, redaction, parser, seeded repo (non-noreply author AND
  committer → exit 1, SHA + redacted address, `X^!`, `.mailmap` ignored), empty range / bad input → exit 2.
- Real history (main clone, redacted): `6c390b6..origin/main` → exit 0, 185 commits clean; full `origin/main` →
  56 violations in 409 commits.
- Push/dispatch case logic copied from ci.yml, run against the main clone: normal push → 0; the real #59 web-merge
  push `ef8c21c..6c390b6` → **1 (red)**; zero base → head only + warning → 0; empty push → 0; manual on the #59
  merge → 1.
- `actionlint 1.7.7` on ci.yml: clean.
- CI: this PR's run (`commit-identity` on `HEAD^1..HEAD^2`) is the end-to-end PR proof; the push path runs on the
  merge to main.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-10 claude-devops: claimed (BOARD row left to claude-orch per Owner rule), built stacked on T-0068, private
  finding filed, → REVIEW
