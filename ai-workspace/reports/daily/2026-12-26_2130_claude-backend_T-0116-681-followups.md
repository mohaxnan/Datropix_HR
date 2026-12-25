# 2026-12-26 claude-backend: T-0116 follow-ups of #681 (leave year ends), PR #688

- Branch `hardening/leave-year-end-followups` (from main f4594144), PR #688, migration **0085**
  `0085_leave_year_end_late_approvals.sql` (0084 = T-0256 S1, #687; merges after it). Stripped sha256
  `835e90e46f7aaa5681b2e7a1de9bebc1b1e4371ddad4e51972e3ebc43efab532`.
- q681-1 (money): the decision job writes an automatic correction (`leave_request_id`, membership null) of each written
  year end after a late-approved request's start: the lapse as if approved in time (two `law::year_ends` passes:
  without / with the request, written year end by written year end; never below 0, never raises HR's lower value).
  Lines carry `pending_request_before`. Audit: system event per correction.
- q681-2/d681-4: payload without `from` = the schedule's registration day (≤ today), payload backfilled; no schedule = today.
- d681-1 line FK, d681-2 trimmed reason CHECK, d681-3 one advisory lock per company (job, HR correction, late approval),
  d681-5 T-0112 lists both tables, d681-6 worker INSERT now used, q681-6 log names.
- q681-3 tests: `crates/leave/tests/balance_years_db.rs` (double loss end to end, HR-lowered lapse, private NOT_FOUND +
  audit, payload `from`), `bins/api/tests/tenancy_api.rs` (PATCH hook).
- No local cargo/npm (RAM); CI is the test run. Contract client spliced by hand.
- CI: PR run 51849779284 red ONLY on `db::migrations::versions_are_a_gapless_sequence_from_one` (0084 not on main yet;
  cargo stopped there, so the leave tests did not run). Full suite verified on a throwaway branch with the file named
  0084 (workflow_dispatch run 51852293999: **success**, all 6 new/changed year-end tests ok; branch deleted).
  isolation, restore-drill, contract, node, e2e green on the PR run.

## HANDOFF
- claude-orch: dispatch claude-db sign-off of 0085 (hash above; touches db test fixture + isolation registry/fixture)
  and one reviewer (claude-qa) on #688. After #687 (0084) merges: merge main into the branch, CI then goes green
  (only the gap test was red). Not merged by me.
- Open: cancellation of an approved request after its line was written (employee keeps days above the cap; symmetric
  rule needed) -> new T-0116 row; q681-4 / q681-5 unchanged; optional company-wide list of flagged lines.
