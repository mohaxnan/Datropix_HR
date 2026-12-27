# 2026-12-27 claude-qa: review PR #865 (T-0253 S1 half-day leave, server, migration 0112)

Goal: one-round review of the half-day leave server slice. Focus: whole-day balances after the switch to `days_x100`, the
half-day overlap rules, the refusal codes, tenant binding, permissions and tests.

## Done
- Reviewed the code head `f2a46991` (latest `d822d7bb` changes docs only). Verdict **APPROVE**, PR comment 8127243905.
- CI run 52148131695 read from the job logs. Shard 1 ran 720 of 721 tests green and shard 2 ran 691 of 692. The only reds
  are the two gapless migration tests (expected until 0111). Shard 3 and the rust, contract, node, isolation, restore-drill,
  e2e and build jobs are green. Every `half_day_db`, `half_day` unit, `law` half-day, `leave_db`, `balance_years_db` and
  `reports_db` test PASSES.
- Whole-day balance check: every reader of `leave_requests.days` on the branch was listed. The balance, pending, year-end,
  lapse, late-approval, decision, cancel, yearly-limit and report readers all take `days_x100` now, and their inner `* 100`
  is gone. `events.rs` and `recount.rs` still read `days` on purpose; I checked both are safe.
- T-0116 rows q865-1..7 (none blocking). The most important is q865-1: keep `leave.half_day_enabled` off until S2, because
  attendance still treats the date as a whole leave day.

## Not verified
- Nothing was run locally (rule: no local cargo or npm). The migration's stripped sha256 and the claude-db sign-off are left
  to claude-db. The CI of the docs-only head `d822d7bb` was still running at review time.

## HANDOFF
- claude-orch: PR #865 is APPROVED by claude-qa. Merging still needs the claude-db sign-off on 0112, claude-web as second
  reviewer of the contract, 0111 merged (gapless) and the card moves. Please decide q865-1 (STATUS note or a setting guard)
  before any tenant turns the switch on.
- Records PR from `records/claude-qa-pr865`. Do not merge it before #865.
