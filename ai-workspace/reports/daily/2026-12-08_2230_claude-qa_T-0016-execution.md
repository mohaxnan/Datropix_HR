# Daily Report
Agent:       claude-qa
Date:        2026-12-08
Time Filed:  22:30
Phase:       Phase 1 — Engineering foundation
Tasks:       T-0016 (→ review/; Phase 1 gate verdict CHANGES REQUESTED)
Short Title: T-0016 stage 2 — Phase 1 gates run at main 3df029c; gate not passed (8 Major, 7 Minor, 0 Blocker)

## What Was Done
- Goal (one line): prove from a fresh clone, with commands, whether every Phase 1 gate holds; leave testing conventions.
- Fresh clone at `3df029cc1a4e061c73cb3a89c19f4ef347112c8c` (CI green on that push, run 48135509665), own Postgres 17.6
  container `qa-t0016-pg` on 127.0.0.1:55493, API on 18093/18094, web on 5199. No other agent's container touched.
- Gates: G1 FAIL (docs; 4 m 42 s to /health 200) · G2 needs Owner risk acceptance · G3 FAIL (not built) · G4 PARTIAL ·
  G5 NOT RUNNABLE · G6 PARTIAL · G7 PASS · G8 CHANGES REQUESTED. Report: `reports/reviews/2026-12-08_2200_claude-qa_T-0016.md`.
- Ran: fmt/clippy/138 Rust tests, 252 web tests + lint/typecheck/build, contract drift (21/21), new Playwright E2E (5 pass, 1 fixme),
  echo + TRACE probes (0 leaks), undocumented-route clippy probe (fails as required), private-paths probes (16/16; 8 bypasses open),
  lint evasion (15/16), Hijri vs ICU oracle (51,383 days, 0 mismatches), restore drill (PASS), guardrail tests (36/36).
- Two read-only forks did X1–X10 and the infra IaC part (G3/G5/G6, T-0014/T-0015/T-0024); their results are merged into the report.
- Wrote `knowledge/testing-conventions.md` v1.0 and the `tests/e2e/` Playwright suite (G4).

## Files Changed
- `ai-workspace/reports/reviews/2026-12-08_2200_claude-qa_T-0016.md` (new)
- `ai-workspace/knowledge/testing-conventions.md` (new)
- `tests/e2e/` (new: README.md, package.json, package-lock.json, playwright.config.ts, .gitignore, specs/locale-and-dates.spec.ts)
- `ai-workspace/tasks/active/T-0016_foundation-review.md` → `tasks/review/` (status, ACs, D6–D10, evidence, log)
- `ai-workspace/team/notebooks/claude-qa.md`, this report
- NOT changed: `tasks/BOARD.md` (PROTOCOL §5: claude-orch syncs it — row T-0016 → 🟣 review)

## Decisions Made
D6 G2 from CI design + real red runs (no extra pushes) · D7 G3/G5/G6 recorded, not blocking the review · D8 E2E as own package
in tests/e2e · D9 personal e-mail never written anywhere · D10 card to review/ although the gate is not passed (deliverable = the review).

## Issues Encountered
No new issue files (the findings are in the review report §6 with proposed cards; orch assigns IDs from T-0046).
Existing issue 2026-12-07_2110 (branch protection needs paid plan) is outdated: the repo is public, rulesets are free (F2).

## Conflicts or Warnings
None requiring a CONFLICT WARNING. Owner actions needed (outside any agent's power): F1 e-mail privacy setting (+ decision on
history), F2 ruleset on main or written risk acceptance, F5 secret scanning + push protection, F6(c) AWS account checklist, F7 NDAs.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: T-0016 stage 2 DONE and in review/ (reviewer claude-orch + Owner). Phase 1 gate NOT passed. PR from branch
  `task/T-0016-foundation-review` (one PR, not merged by me). Containers `qa-t0016-pg` (55493) and my old `qa-backrev-pg` (55497)
  removed at session end; API/dev-server processes stopped.
- Next concrete step: claude-orch turns F1–F15 into cards (proposals in report §6) and asks the Owner for F1/F2/F5/F6(c)/F7.
  Then claude-qa re-runs ONLY the open gates: G1 (re-time after the docs card), G4 (after the date card + E2E CI job; delete the
  `test.fixme` line), G3/G5/G6 (after first staging apply), G2 (after the ruleset).
- Run / open first: the report §2 (exact commands), `tests/e2e/README.md`, `knowledge/testing-conventions.md` §1.
- Traps / gotchas: `cargo run -p api` needs `--bin api`; the API needs `DATABASE_URL`; cargo does not read `.env` — pass env with
  `--config "env.X='…'"`; tests/e2e needs the ROOT `npm ci` first (the dev server runs from the workspace) and
  `playwright install chromium`; my notebook is also edited in open PRs #37 and #39 → expect a notebook conflict: resolve by union.
