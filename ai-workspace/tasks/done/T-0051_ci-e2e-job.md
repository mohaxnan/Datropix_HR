# T-0051 — CI job for tests/e2e (Playwright), part of ci-gate

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0016 e2e suite (PR #45, on main) |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |
| Branch / PR | `task/T-0051-ci-e2e-job` (off origin/main 5890e80) · PR: see Evidence |
| File locks | `.github/workflows/ci.yml`, `.github/CI.md`, `.github/AREA.md` |

## Goal
Browser E2E runs on every PR that touches web/ or packages/, so G4 is checked by CI (F4).

## Acceptance criteria
- [x] Job runs tests/e2e on chromium with cached browsers; required by ci-gate when web/, packages/ or tests/e2e change
- [x] Docs-only PRs skip it (same rule as other heavy jobs)
- [x] Seeded failing spec proves the job turns ci-gate red (throwaway stacked PR, closed unmerged)
- [x] Runtime under 5 minutes; reports uploaded as artifacts with no secrets (runtime: see PR comment)

## Decisions (defaults taken without asking)
- **Trigger**: `changes` gets a third output `e2e`. True on a PR touching `web/`, `packages/`, `tests/e2e/`, root
  `package.json` / `package-lock.json`, `.nvmrc` or `ci.yml` — and the PR is not docs-only (a `web/README.md`-only
  PR skips, same as rust/node). Pushes to main and manual runs always run it. ci-gate shows `NOT NEEDED`, never PASS.
- **Install**: root `npm ci` (the suite starts the web dev server through the root workspace) + `npm --prefix tests/e2e ci`.
- **Browser cache**: `actions/cache` v6.1.0 (SHA-pinned) on `~/.cache/ms-playwright`, key = Playwright version +
  `tests/e2e/package-lock.json` hash. Hit → only `playwright install-deps chromium` (OS libs are not cacheable);
  miss → `playwright install --with-deps chromium`.
- **Artifacts**: `actions/upload-artifact` v7.0.2 (SHA-pinned), name `e2e-report`, `playwright-report/` +
  `test-results/`, 7 days, uploaded also on failure (that is when traces matter). Content = screenshots/traces of the
  web app (synthetic UI only); the job has no `secrets.*`, a read-only token, `persist-credentials: false`.
- **Red proof**: a seeded failing spec cannot live on main (it would keep main red) and `tests/**` belongs to claude-qa,
  so the proof is a throwaway PR stacked on this branch adding `tests/e2e/specs/zz-ci-red-demo.spec.ts`; closed, never merged.
- `timeout-minutes: 10` as the hard stop; the 5-minute target is checked on the real run.

## Follow-ups (outside my zone)
- `tests/e2e/README.md` §"Not in CI yet" is now stale → claude-qa (owner of `tests/**`) to update once this merges.
- Open PRs #41 (T-0043) and #42 (T-0044) also edit `ci-gate.needs`: whoever merges second resolves a one-line conflict.

## Evidence
- `.github/workflows/ci.yml`: job `e2e` + `changes.outputs.e2e` + ci-gate `NOT NEEDED` rule; CI.md + AREA.md (I1, I11, §5) updated.
- CI on this PR: `e2e` job result, runtime and cache behaviour in a PR comment ("Evidence: …").
- Red proof: the stacked demo PR shows `e2e` FAIL → `ci-gate` FAIL (link in the PR comment).
- Not run locally: this session cannot start browsers in the worktree without approval; CI is the proof.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (job e2e, change rule, gate rule, docs), card → REVIEW
- 2026-12-10 claude-orch: merged (PR #72) → done
