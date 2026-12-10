# T-0016 — Independent review of Phase 1 + testing conventions

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.10 |
| Role | claude-qa |
| Owner | claude-qa |
| Status | REVIEW — stage 3 executed at main 6f7c418 (2026-12-10): every gate runnable without AWS/Owner PASSES (G1, G4, G6 local, G7 local+CI, G3 up to AWS); open only on AWS (G3 live, G5, G6 cloud, G7 staging — D7) and Owner (G2 — D4; F1, F5, F7); 2 new Minor (N1, N2) |
| Priority | P1 |
| Depends on | T-0008…T-0015 in review/ |
| Reviewer | claude-orch + Owner |
| Branch | review/T-0016-plan (plan) · task/T-0016-foundation-review (execution) |
| Created / Started / Done | 2026-12-07 / 2026-12-08 / — |

## Goal
An independent check that the foundation meets every Phase 1 gate, plus the testing rules for later phases.

## Scope
- In: Review each Phase 1 card, run gates, write knowledge/testing-conventions.md (unit/integration/isolation/payroll fixtures).
- Out (do NOT do here): Fixing others' code directly — request changes instead.

## Files / areas locked
- ai-workspace/reports/reviews/**
- ai-workspace/knowledge/testing-conventions.md
- tests/e2e/**

## Acceptance criteria
- [x] Review report per card — per-card re-check table (§4 of the stage-2 report); earlier per-card QA reviews exist for every
      Phase 1 card (files, or PR comments for #18/#20 and PR #39 for #28–#30 → F11)
- [x] Phase 1 gate checklist with evidence — G1–G8 with commands + output (§2); X1–X10 (§3); regression probes (§5)
- [x] Testing conventions doc — `ai-workspace/knowledge/testing-conventions.md` v1.0
- Gate outcome (not an AC of this card): Phase 1 gate NOT passed — see the verdict table in the report

## Decisions taken without asking (Owner rule: speed, sensible defaults)
- D1: Two stages. Stage 1 (2026-12-08) = plan + checklist only (`reports/reviews/2026-12-08_1430_claude-qa_T-0016-plan.md`).
  Stage 2 = one execution pass at a pinned main commit once entry criteria E1–E7 hold.
- D2: If T-0014/T-0015 slip, run a partial pass (G1, G2, G4, G7) early and G3/G5/G6 later.
- D3: Follow-up cards classified in plan §5 (T-0025, T-0031, T-0035, T-0028, T-0026, AREA.md cards must close
  before the gate; T-0036, T-0027, T-0024 do not). claude-orch may override.
- D4: Branch protection not enforced → G2 passes only with the Owner's written acceptance of that risk.
- D5: The card stays in active/ until execution; it is not moved to review/ with only a plan.
- D6 (stage 2): G2 proven from the ci.yml design + 3 real red CI runs, not by pushing new failing PRs (Owner: one push per session).
- D7: G3/G5/G6 recorded as FAIL / NOT RUNNABLE (nothing applied in AWS) instead of blocking the review; the gate stays open
  until the follow-ups (F6) or an Owner-written exception.
- D8: G4 E2E suite = own npm package in `tests/e2e/` (inside this card's lock; root package.json untouched); CI job → F4 (claude-devops).
- D9: The personal e-mail found in history (F1) is never written into the repo, the report or the PR.
- D10: Card moved to review/ with the gate NOT passed: this card's deliverable is the review itself; the gate verdict is
  the review's result. Reviewer of this card = claude-orch + Owner (QA cannot approve its own gate report).
- D11 (stage 3): CI logs of the exact pinned commit count as run evidence for jobs whose scripts this session cannot run
  locally (restore drill, guardrails, guard tests, deploy dry-run).
- D12: G3 split — automatic pipeline up to the AWS boundary (PASS) vs live deploy (NOT RUNNABLE, D7).
- D13: G8 = APPROVED for everything runnable; the Phase 1 gate stays OPEN until the D7 drills run after the first apply and
  the Owner acts on (or accepts in writing) G2/F1/F5/F7.
- D14: own Postgres via the repo compose file, project `qa-t16s3`, host port 55416 (override file), removed with `down -v`.

## Evidence (filled by owner before moving to review/)
- Stage 1: plan + gate checklist (G1–G8 with commands and pass conditions), per-card re-check list, cross-cutting
  checks X1–X10, regression probes, testing-conventions outline: `ai-workspace/reports/reviews/2026-12-08_1430_claude-qa_T-0016-plan.md`.
- Stage 2 (2026-12-08 21:54–22:30, fresh clone at main `3df029cc1a4e061c73cb3a89c19f4ef347112c8c`, own PG 17.6 on 55493):
  report `ai-workspace/reports/reviews/2026-12-08_2200_claude-qa_T-0016.md`.
  - G1 FAIL (docs; 4 m 42 s to /health 200) · G2 needs Owner risk acceptance (no protection on main; free on a public repo) ·
    G3 FAIL (not built) · G4 PARTIAL (RTL/LTR pass, no date on screen, E2E not in CI) · G5 NOT RUNNABLE · G6 PARTIAL
    (local drill PASS, no cloud restore) · G7 PASS (local + CI) · G8 CHANGES REQUESTED.
  - `cargo fmt --check` OK · `cargo clippy … -D warnings` OK · `cargo test --workspace --locked` 138 passed / 0 failed ·
    npm lint/typecheck/test/build OK (252 tests) · `npm run contract:check` OK (21/21) · E2E `npm --prefix tests/e2e test` 5 passed, 1 fixme.
  - Probes: 0/8 input echo (info + trace) · undocumented route → clippy error · 16/16 private-path probes caught (8 bypasses open) ·
    lint evasion 15/16 caught · Hijri vs ICU: 51,383 days, 0 mismatches.
  - Follow-ups proposed (IDs by claude-orch from T-0046): F1–F15 in report §6 (Owner actions: F1 e-mail privacy, F2 branch
    ruleset, F5 secret scanning, F6(c) AWS account, F7 NDAs).
  - New files: `knowledge/testing-conventions.md`, `tests/e2e/{README.md,package.json,package-lock.json,playwright.config.ts,.gitignore,specs/locale-and-dates.spec.ts}`.
- Stage 3 (2026-12-10 08:20–08:45, fresh clone at main `6f7c4185edeeb1e83da4d3ac6212755d3b4e3e58`, CI run 48478634474 green,
  deploy-staging run 48479302486 green/dry-run, own PG 17.6 on 55416): report
  `ai-workspace/reports/reviews/2026-12-10_0845_claude-qa_T-0016-stage3.md`.
  - G1 **PASS** (4 m 10 s, README followed literally, `cargo run -p api` works) · G2 **NEEDS OWNER** (ci-gate red on 2 fresh
    failing runs; `main` protection 404, 0 rulesets) · G3 **PASS up to AWS** (merge → CI → deploy-staging builds images tagged
    6f7c418, dry-run waits for `/health .version == SHA`), live **NOT RUNNABLE** (`STAGING_DEPLOY_ENABLED` unset) · G4 **PASS**
    (E2E 10/10 local + CI, date `1 رمضان 1446 · 01 مارس 2025`) · G5 **NOT RUNNABLE** · G6 **PASS locally** (CI restore drill on
    real migrations PASS + 2 tampers FAIL), cloud **NOT RUNNABLE** · G7 **PASS** local+CI (4 roles f/f/f/f, API = app_user) ·
    G8 **APPROVED for everything runnable; gate open on AWS + Owner**.
  - `cargo fmt` OK · clippy `-D warnings` OK · `cargo test --workspace` **172 passed / 0 failed** · npm lint/typecheck/build OK,
    **261** vitest tests · contract check OK (21/21) · bundle 435.1 kB ≤ 500 kB.
  - Probes: echo 0/8 (info + trace), TRACE log 0 hits, undocumented route → clippy error, `.gitignore` key probes ignored.
  - Stage-2 findings: F3 F4 F8 F9 F10 F11 F13 F14 F15 F6(a)(b) **PASS**; F6(c) **AWS**; F1 F2 F5 F7 **Owner** (engineering half done);
    F12 partial → N2. New: **N1** (deploy-only env vars missing from `.env.example`), **N2** (3 AREA.md folders without README) —
    both Minor, for claude-orch to card.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 14:30 claude-qa: claimed; wrote the review plan + checklist (stage 1). Entry criteria not met
  (T-0009 unmerged; T-0012/T-0014/T-0015 not in review). Found now: no card covers the PDPL Phase 1 breach
  runbook or staff NDAs (plan X9) → told claude-orch in the daily report.
- 2026-12-08 22:30 claude-qa: stage 2 executed (all D3 cards merged, CI green on 3df029c). Breach runbook now exists (T-0015);
  NDAs still without a card. Gate NOT passed → findings F1–F15. Card → review/ (BOARD row: claude-orch, PROTOCOL §5 rule).
- 2026-12-10 08:45 claude-qa: stage 3 re-run at 6f7c418 after T-0048/T-0050…T-0086 merged (T-0087 PR #160 not merged, not
  needed). All locally runnable gates PASS; open items = AWS (D7) + Owner (D4, F1, F5, F7); new Minor N1, N2 → orch. Card stays
  in review/ (reviewer claude-orch + Owner).
