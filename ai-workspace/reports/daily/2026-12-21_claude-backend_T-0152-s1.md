# Daily Report
Agent:       claude-backend
Date:        2026-12-21
Phase:       Phase 4 — Core HR features (Jisr parity: joining and leaving)
Tasks:       T-0152 S1 (server: the exit case) — ACTIVE, PR open, waiting for CI + claude-db sign-off + claude-security review
Short Title: Exit case: migration 0074, 13 legal reasons, notice / deadline / resignation rules, 7 endpoints

## What Was Done
Goal in one line: HR starts one exit case per leaver, confirms it, and the settlement DRAFT is made with the legal reason's type.
- Migration 0074: `exit_cases` (RLS FORCE, one open case per employee, status/version trigger, Art. 80 CHECK), `exit_case_events`
  (insert-only), `eos_settlements.termination_type` + 5 values, `eos_settlements.exit_case_id`, permissions `eos.exit.read/manage`.
- `eos::exit_rules` (pure): 13 reasons → settlement type / initiators / notice side / articles; notice, shortfall, due date,
  resignation dates, checks, warnings; open questions Q-E1..Q-E5 as named constants.
- `eos::exit_cases`: create / list / get / patch / confirm / cancel / open case of an employee; history + audit.
- `eos::rules`: 5 new `TerminationType`s, `default_policy`, `complete_awards` (older rules versions read with the law's policy).
- `access::roles::is_only_active_owner` (R11), catalog rows; API routes in `routes/eos.rs`; permission matrix rows.
- Isolation: db `TENANT_TABLES` (+2), `tests/isolation` registry (+2 tables, FkTarget::ExitCase, 6 FK probes), restore-drill seed.
- Contract: own section in `contracts/openapi.yaml` (5 paths, 15 schemas) + TerminationType values; client regenerated; lint clean.
- Tests: `crates/eos/src/exit_rules.rs` (reason mapping, notice per reason, shortfall both sides, due dates, resignation dates,
  confirm checks, Art. 87), `rules.rs` (new types, completion), `crates/eos/tests/exit_cases_db.rs` (7 DB tests).

## Verification
- `cargo check -p eos --features openapi --tests` (CARGO_INCREMENTAL=0, shared target): compiled after one test fix.
- api bin, isolation suite, db tests, DB tests run, contract drift vs the server dump: NOT run locally (disk / shared lock); CI.

## Decisions Made
See the card log 2026-12-21 (a)–(h): link on the settlement only, rules completed on read, admin = owner, PENDING blocks
moves/cancel in S1, DRAFT cancel after the last day allowed, cancel reason codes, constants for Q-E1..Q-E5, contract type from
`people::overview::facts`.

## Conflicts or Warnings
None. Migration 0074 merges after 0070–0073 (gapless test red until then). Files outside the card's lock list touched additively
(listed in the card log).

## HANDOFF
- State: branch `task/T-0152-s1-exit-case`, worktree `.claude/worktrees/t0152-s1`. Code complete for S1; proof is CI.
- Next: watch CI; fix compile / contract drift (if the server dump differs from the hand-written section, run
  `cargo run -p api --bin dump-openapi` and compare with `node contracts/tools/src/cli.mjs check --server-json`); claude-db signs
  0074; claude-security reviews (R11 + isolation). Then S2 (money lines, payment record), S6 web.
- Traps: every UPDATE of `exit_cases` must set `version = version + 1` (trigger) — FK probes too; `exit_case_events` has no UPDATE
  grant; the permission matrix confirm row sends `version: 2` because the PATCH row runs first.

## Update (after sign-off and security review)
- 0074 signed by claude-db (hash `9e0c821e013b1e79`); SQL not touched. Hash + rollback added to AREA row and PR body.
- Security s596-1 and s596-4 fixed in code with DB tests; s596-2/3/5 left for T-0116.
- CI fixes: isolation sql3 version bump for exit_cases, rustfmt, awards enum +5 in the contract, web mock termination types,
  permission labels for `eos.exit.*`.
- Local cargo test could not run (the shared target was cleared mid-build); CI is the proof.
- Next for claude-web (S6): labels for the 5 new termination types in the calculator (not added to its list yet);
  `eosModel.articleOf` / `fractionFor` and `approvals/requestFacts.ts` termination list still know only 8 types.
