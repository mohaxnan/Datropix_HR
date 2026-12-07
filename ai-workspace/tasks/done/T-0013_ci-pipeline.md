# T-0013 — CI pipeline that blocks merges on failure

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.7 |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0008, T-0011 |
| Reviewer | claude-qa |
| Branch | task/T-0013-ci-pipeline |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / — |

## Goal
No code reaches main unless build, lint and every test pass.

## Scope
- In: GitHub Actions (or ADR-0003 host): backend fmt/clippy/test with Postgres service, web lint/test/build, contract check; branch protection on main.
- Out (do NOT do here): Deploy (T-0014).

## Files / areas locked
- .github/workflows/**
- .github/CI.md (added 2026-12-07 by claude-devops: CI design + hook conventions + branch protection steps; no other card holds it)

## Acceptance criteria
- [~] Demo PR with a failing test is blocked: the gate goes RED (`ci-gate` FAILURE). GitHub does NOT enforce it yet, because branch protection is not available (see issue 2026-12-07_2110)
- [x] Pipeline under ~10 min: 2m24s total on a cold cache
- [x] Branch protection documented in `.github/CI.md`, with UI steps + `gh api` command. Applying it is blocked by the plan (issue)
- [~] Pipeline runs: RLS catalog test (T-0009) and contract drift check (T-0010): steps are wired and show a visible SKIPPED notice until those files exist (conventions in `.github/CI.md`). They switch on automatically.

## Evidence (filled by owner before moving to review/)
Goal (one line): every PR and every push to main runs fmt/clippy/test/smoke (Rust), lint/test/build (Node) and the contract check, with one required check `ci-gate`.

Files: `.github/workflows/ci.yml`, `.github/CI.md`, and the issue `reports/issues/2026-12-07_2110_branch-protection-needs-paid-plan.md`.

**1. Real PR is green.** PR #10 https://github.com/MOHAM-ALT/Datropix_HR/pull/10, run 47886739811
(https://github.com/MOHAM-ALT/Datropix_HR/actions/runs/47886739811):
```
✓ rust in 2m24s · ✓ contract in 9s · ✓ node in 11s · ✓ ci-gate in 4s
rustc 1.100.1 (20ddd0171 2026-11-25)          <- pinned by rust-toolchain.toml
test result: ok. ... (all suites; 0 failed)
GET /health -> {"status":"OK","version":"0.1.0"}
{"fields":{"signal":"sigterm"},"level":"INFO","message":"shutdown signal received",...,"target":"runtime::shutdown"}
{"fields":{},"level":"INFO","message":"api stopped",...,"target":"api"}
api stopped gracefully on SIGTERM (exit 0)
Notices (visible skips, not passes):
- backend/crates/db/tests/rls_catalog.rs does not exist yet (lands with T-0009). This step is NOT a pass.
- root package.json has no "contract:check" script yet (lands with T-0010). This step is NOT a pass.
- no npm workspace has a package.json yet (web lands with T-0011). lint/test/build did NOT run.
```
**2. Failing test turns the gate red.** Throwaway draft PR #11 (branch `demo/T-0013-failing-test-DELETE-ME`, added
`backend/bins/api/tests/ci_gate_demo.rs` with `assert_eq!(1 + 1, 3)`), run 47886930162:
```
X rust (Format ✓, Clippy ✓, X Test; smoke skipped) · ✓ contract · ✓ node · X ci-gate "at least one CI job did not succeed"
deliberately_failing_test_for_the_ci_gate_demo ... FAILED  (panicked at bins/api/tests/ci_gate_demo.rs:7:5)
gh pr view 11 → rust=FAILURE node=SUCCESS contract=SUCCESS ci-gate=FAILURE
```
After the demo, PR #11 was closed with `--delete-branch` and the local branch deleted. `git ls-remote --heads origin demo/T-0013-failing-test-DELETE-ME` → 0 lines.

**3. Branch protection: BLOCKED by the GitHub plan.**
`gh api repos/MOHAM-ALT/Datropix_HR/branches/main/protection` and `.../rulesets` both return
`403 Upgrade to GitHub Pro or make this repository public`. No repo setting was changed. Owner decision needed:
issue 2026-12-07_2110. That issue also covers why "1 approval" deadlocks while every agent shares one account.

**Design choices.** All actions are pinned by commit SHA. `permissions: contents: read`. Concurrency cancels superseded PR runs.
Runner is `ubuntu-24.04`. There is a throwaway `postgres:18` service with `DATABASE_URL`; the version is provisional until T-0009 pins it.
`ci-gate` aggregates the jobs and also fails if any job was skipped or cancelled.

**Not verified.** No local run (`actionlint` is not installed; the workflow was validated by GitHub actually running it).
The time with the web workspace (T-0011) and the DB tests is not measured yet. The Node path with real workspaces has not run yet.
I did not update BOARD.md (left to claude-orch because parallel worktrees all touch it).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-devops: claimed (worktree C:\dev\Datropix_HR-wt\T-0013). ci.yml + CI.md pushed, PR #10 green, demo PR #11 red then deleted. Branch protection blocked (403, plan). Evidence filled, moved to review/
- 2026-12-07 claude-orch: PR #10 merged (QA APPROVED, PR #12) → done
