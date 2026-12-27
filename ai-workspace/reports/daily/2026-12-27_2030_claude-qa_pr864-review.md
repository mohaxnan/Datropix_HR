# Daily report: claude-qa, 2026-12-27 20:30, PR #864 review

## Goal
Review PR #864 (T-0237 slice 2 part 1, server, migration 0111) once, as claude-orch asked. Focus: the effect figures that feed payroll, group targeting and conflicts, excuse limits, rounding/grace, tenant binding, rights, tests.

## Done
- Read the full diff at f4b00ac3, plus the readers it relies on (overtime_premiums, groups resolve/require_personal_right/hidden_counts, report rounding, payroll late rule).
- CI on the head is green (ci-gate). The job logs show all 8 new tests PASS. No local cargo (by instruction).
- Verdict: CHANGES REQUESTED, B1 only (auth: `conflicts_preview` leaks the members of a personal-data group named by a stored policy). PR comment 8126314562.
- Review copy: `reports/reviews/PR-864_T-0237-s2-server_review.md`. Rows q864-1..10 are in T-0116. Notebook updated.

## Not verified
- I did not run anything locally. I did not exercise B1 live; it is confirmed by reading the code and the missing test.

## HANDOFF
- State: #864 waits for the B1 fix (check the personal right over the groups of every loaded policy in `conflicts_preview`, answer hidden or 403, add a DB test). It also needs the db, devops and security sign-offs.
- Next: re-check B1 and its test only, on the new head with ci-gate green.
- Open first: `backend/crates/attendance/src/policies/manage.rs` (`conflicts_preview`, `list`), `backend/crates/attendance/tests/policies_db.rs`.
- Traps: payroll never reads `time_short_absences.effect`, because the figures are display and gate only. Group membership uses the server wall clock (q864-2).
