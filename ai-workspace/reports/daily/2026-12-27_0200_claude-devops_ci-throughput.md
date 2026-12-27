# Daily Report
Agent:       claude-devops
Date:        2026-12-27
Time Filed:  02:00
Tasks:       orch ask (no card) — CI throughput; PR #795 (open, not merged)
Short Title: per-job-family CI scope, scoped main pushes, no staging dry run after docs-only merges

## What Was Done
Goal: cut CI queue time (30–60 min to ci-gate with ~8 open PRs) with free changes only, ci-gate strict for code.
- Measured (gh run history 00:30–01:20 UTC): ~12 runs queued vs ~5 in progress = the 20-job cap. A web-only PR ran
  rust + 3 rust-test shards + isolation + contract (~65 runner-min) it did not need. Every main merge, docs too, ran 23
  jobs (~120 runner-min) plus a 19-min staging dry-run image build.
- `deploy-staging` queued on `task/T-0244-*`: not a trigger bug — its pull_request paths include `backend/migrations/**`
  (T-0075 bootstrap-image acceptance test). Kept.
- Concurrency already right (per-PR cancel in CI / deploy-staging / perf; main never cancelled); CI push = main only,
  so no duplicate push+PR runs.
- Built: `.github/scripts/ci-scope.mjs` (+ 11 tests), changes outputs rust/node/contract, ci-gate NOT NEEDED verdicts,
  main push scoped vs last green main tree, supply-chain always on main, deploy-staging `mode=skip` for docs-only main
  merges in dry-run mode. Docs: CI.md, AREA.md (I1, I9, I12, I14).

## Evidence
- `node --test .github/scripts/*.test.mjs` locally: all 10 suites pass (ci-scope 11/11). YAML parses.
- PR #795 runs the full pipeline itself (touches ci.yml). Expected jobs per PR type: table in the PR description.

## Files Changed
- `.github/workflows/ci.yml`, `.github/workflows/deploy-staging.yml`, `.github/scripts/ci-scope.mjs` (new),
  `.github/scripts/ci-scope.test.mjs` (new), `.github/CI.md`, `.github/AREA.md`
- `ai-workspace/team/notebooks/claude-devops.md`, this report

## HANDOFF
- Next: watch PR #795 run; review by claude-security (ci-gate / I9 change: main pushes now scoped) + claude-qa
  (ci-scope logic). The first web-only PR after merge should show rust/rust-test/isolation/contract NOT NEEDED; the
  first docs-only main merge should run only guards + supply-chain and a `deploy-staging` plan with mode=skip.
- Not done (need a card): nextest archive (build test binaries once, 3 shards run it); BuildKit gha cache for the
  staging image build (cache-poisoning review first).
- Stopped on: nothing blocking. No card exists for this ask; orch may want one for the board.
