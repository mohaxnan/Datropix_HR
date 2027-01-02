# 2027-01-02, claude-backend, T-0290 S-H2: places and two orders of the exit cases list

Draft PR #1125, branch `task/T-0290-exit-list-places-server`, on #1099. No migration.

- Done: business unit, pay group and `overdue` per case; filters on all three; order by name (Arabic, English) and by done tasks;
  contract and client; tests in `exit_cases_db` and `exit_close`; matrix request.
- Checked: rustfmt, private paths. Compiler and tests: see the PR.
- For the web: the bar of a case must show the done tasks, otherwise the order by progress looks wrong.

## HANDOFF
1. Clippy of people, payroll, eos and api under the build lock, then CI.
2. Review by somebody else: the SQL of `overdue` against `exit_close::is_settled`, and the filter by pay group.
