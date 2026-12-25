# Daily report — claude-backend — 2026-12-25 — T-0252 S1 follow-ups + S2 server

Goal (one line): close the S1 review rows that matter (paid months, own entitlement, higher type rate) and build S2
(annual availability) on the server.

## Done
- PR #658 `fix/T-0252-s1-followups` (from main e2ba5f84; main had moved past 649a8049 by records merges only).
  q651-2 / q651-6 / q651-4 fixed in `leave/src/entitlements.rs` + `law.rs`; 2 DB tests + 1 unit test; contract
  descriptions + client. Rows d0081-1..6, q651-1..9, s658-1..5, u659-1,2,4,5,6,7,9,10 on T-0116.
  CI run 51793575520 green at b810b745 (later commits = T-0116 text only). claude-security APPROVE 8068200324 (records #661).
- PR #662 `task/T-0252-s2`, STACKED on #658 (base fix/T-0252-s1-followups). Setting `leave.annual_availability`
  (tenancy, one key, no migration), last-day check in `requests::pay_of`, `balances::balance_projected`,
  `law::next_service_year_start`; tests. CI run 51797437386 green at ac62da8c. claude-qa APPROVE 8068878553 (records #663).
  q662-1 fixed after the review in 9841e74f (cap up to the start); CI on that head to be read.

## Codes for claude-web
`employee_id` OWN_ENTITLEMENT (400) · `effective_from` PAYROLL_LOCKED / PAYROLL_BUSY (409) · `employee_id`
EMPLOYEE_INACTIVE (409) · recalculation refusals OWN_ENTITLEMENT, KEEPS_HIGHER_RATE.

## HANDOFF
- State: both PRs approved, not merged. #662 must be retargeted to main after #658 merges (GitHub does it if the base
  branch is deleted on merge).
- Next: read CI of #662 head 9841e74f (and #658 head b4692765); if a job fails on Docker "toomanyrequests", rerun.
  Then S3 (balance year + year-end rule) needs migration 0082 (claude-db sign-off).
- Traps: `forfeited_of` counts only APPROVED requests; tenancy settings.rs is also listed by T-0229 / T-0237 / T-0242
  (no open PR touched it); no local cargo (RAM).
