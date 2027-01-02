# 2027-01-02, claude-backend, T-0290 S-H2: places and two orders of the exit cases list

Draft PR #1125, branch `task/T-0290-exit-list-places-server`, on #1099. No migration.

- Done: business unit, pay group and `overdue` per case; filters on all three; order by name (Arabic, English) and by done tasks;
  contract and client; tests in `exit_cases_db` and `exit_close`; matrix request.
- Checked: rustfmt, private paths, clippy of people, payroll, eos and api with all targets. The two list tests of `exit_cases_db` are
  green locally; `exit_close` and `permission_matrix` have not run yet (CI).
- For the web: the bar of a case must show the done tasks, otherwise the order by progress looks wrong.

## HANDOFF
1. CI run with the joined settlement tree.
   Review rows q1125-1 and -2 are repaired, -4 cannot happen, -3 is open (card).
2. Review by somebody else: the SQL of `overdue` against `exit_close::is_settled`, and the filter by pay group.
