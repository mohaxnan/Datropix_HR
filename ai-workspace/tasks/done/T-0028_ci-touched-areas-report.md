# T-0028 — CI touched-areas report (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Started | 2026-12-08 |
| Branch | task/T-0028-ci-touched-areas · PR https://github.com/mohaxnan/Datropix_HR/pull/6 |
| Priority | P1 |
| Depends on | T-0013, T-0030 (both lock .github/**; run in sequence) |
| Reviewer | claude-qa + claude-security (second owner of .github/**) |
| Created | 2026-12-07 (ADR-0014) |

## Goal
On every PR, CI lists the areas the PR touches and their owners (parsed from `ai-workspace/team/OWNERSHIP.md`), so claude-orch can route owner sign-offs, and fails when a changed path has no owner.

Added scope (Owner via claude-orch, 2026-12-08, CI cost hygiene): `concurrency: cancel-in-progress` per PR; skip the
heavy rust/node jobs when only `ai-workspace/**` or `*.md` changed, with `ci-gate` treating "not needed" explicitly
(never a silent pass); `persist-credentials: false` on every checkout.

## Files / areas locked
- .github/**, infra/ci/**

## Acceptance criteria
- [x] A parser reads the OWNERSHIP table (one glob per row, last match wins) — unit tests cover: exact file, `**` glob, precedence override, no-match
- [x] Job output (step summary, and a PR comment if permitted) lists: touched path → area owner → second reviewer, grouped by owner
- [x] Re-push updates the same comment, never duplicates it
- [x] A changed path that matches no row fails the job (fixture test proves it)
- [ ] Workflow permissions stated explicitly; any `pull-requests: write` is reviewed and approved by claude-security; no `pull_request_target` — stated + no `pull_request_target`; **claude-security approval pending**
- [x] The job is included in `ci-gate` (or the card states why not)
- [x] Evidence: links to a CI run showing the report on a real PR

## Evidence
- **Parser + tests:** `.github/scripts/touched-areas.mjs` (Node built-ins only), `.github/scripts/touched-areas.test.mjs`,
  fixture `.github/scripts/fixtures/ownership-no-fallback.md`. Local `node --test .github/scripts/touched-areas.test.mjs`
  → `tests 12 · pass 12 · fail 0`. Tests by AC: exact file = `exact file pattern matches only that path`; `**` =
  `** glob matches any depth, * stays inside one segment`; precedence = `last matching row wins (...)`; no-match =
  `a path that matches no row is reported as unowned` + `CLI fails (exit 1) when a changed path has no owner — fixture`.
  Also: malformed table fails, untrusted path text cannot break the markdown, the real OWNERSHIP.md parses.
- **Report on a real PR:** PR #6 run https://github.com/mohaxnan/Datropix_HR/actions/runs/47942290745 — job
  `touched-areas` (summary) + comment https://github.com/mohaxnan/Datropix_HR/pull/6#issuecomment-7499164065
  (8 paths, 2 owners: claude-devops/claude-security 5, claude-orch/claude-qa 3; a rename lists both old and new path).
  Stacked PR #7 run https://github.com/mohaxnan/Datropix_HR/actions/runs/47942366734 posts its own report.
- **Same comment on re-push:** the job looks up the bot comment starting with `<!-- touched-areas-report -->` and
  PATCHes it. Proof: this evidence commit is a re-push of PR #6 — see the "updated the existing comment 7499164065"
  line in that run's `touched-areas-comment` log and `gh api repos/mohaxnan/Datropix_HR/issues/6/comments` = 1 bot comment.
- **Permissions:** workflow `contents: read`; only `touched-areas-comment` has job-level `pull-requests: write`; it has
  no checkout and runs no PR code; skipped for fork PRs. `git grep -nE 'pull_request_target|self-hosted|secrets\.' .github/workflows/` → nothing.
  Repo default workflow token = `read` (`gh api repos/mohaxnan/Datropix_HR/actions/permissions/workflow`).
- **ci-gate:** `touched-areas` is in `ci-gate.needs`. `touched-areas-comment` is NOT: it is a convenience (skipped on
  fork PRs by design); the report itself lives in the gated job.
- **Cost hygiene:**
  - `concurrency` with `cancel-in-progress` for pull requests was already in `ci.yml` (T-0013); comment added.
  - Code PR #6: all jobs ran, all PASS (run 47942290745, ≈1 min wall).
  - Docs-only PR #7: `rust` / `node` / `contract` skipped; `ci-gate` log:
    ```
    changes        PASS
    rust           NOT NEEDED (docs-only change: ai-workspace/ or *.md)
    node           NOT NEEDED (docs-only change: ai-workspace/ or *.md)
    contract       NOT NEEDED (docs-only change: ai-workspace/ or *.md)
    private-paths  PASS
    touched-areas  PASS
    ```
    plus notice "ci-gate passed WITHOUT build/test jobs" and the same table in the run summary.
  - Push to `main` / manual run → `heavy=true` always.
  - Every `actions/checkout` has `persist-credentials: false` (6 checkouts).
- **Docs:** `.github/CI.md` — job table, "Cost hygiene", "Security notes", "Touched-areas report".

## Decisions taken (Owner asked for speed; defaults recorded here)
1. Parser in Node (built-ins only, no npm install) in `.github/scripts/`; Node from `.nvmrc` via the pinned setup-node.
2. `*` = one path segment, as OWNERSHIP.md says (so `*.docx` matches root files only, unlike CODEOWNERS).
3. Changed paths = merge-commit diff `HEAD^1..HEAD`, `--no-renames` (a move touches both areas).
4. Comment posted by a separate job with no checkout (least privilege) — report passed as a base64 job output.
5. Owner/reviewer cells must be agent ids (`[a-z0-9-]`) or `—`: blocks `@mention` spam via an edited OWNERSHIP.md.
6. Docs-only = every path under `ai-workspace/` or ending in `.md`, pull requests only; any newline in a name = not docs.

## Not verified
- The gate's FAIL path for a skip that is not "not needed" (e.g. `changes` failed) was checked by reading the jq,
  not by a live red run (no jq on this machine; a red demo PR would cost another push). Reviewer may want a red demo.
- Fork-PR behaviour (comment job skipped) — no fork exists; follows from the `if:`.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-orch: ACs made testable after claude-qa review of PR #15
- 2026-12-08 claude-devops: claimed; built parser + tests, touched-areas + comment jobs, docs-only skip, persist-credentials; PR #6 green; → REVIEW

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
