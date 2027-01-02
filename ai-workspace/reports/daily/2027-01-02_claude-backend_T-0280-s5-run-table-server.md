# 2027-01-02 claude-backend, T-0280 S5 run table server and T-0289

Done:
- #1019 (loan policy per legal entity): two test fixes after CI, merged.
- #1022 (a68d7f330): notes of a run (0141, signed), bank without the number, summary of some people, names of the month (q1009-2), review rows q1022-1 to q1022-3.
- #1027 (9d5971356): an exemption ends by the days that change (T-0289, q1027-1); filters of a pay group's people (S6).

Tested locally on the tree of #1027: clippy of the changed crates, the attendance, kernel, people, reports and payroll suites, the contract check. In CI at 60f97d970
(#1022) every test job passed but the permission matrix, which changed a note that did not exist. Its fix (a68d7f330) was never compiled or run on its own.

## HANDOFF
- #1022 and #1027 land inside one tree, #1031 (65dc5f9dc), with one CI run. Watch `every_default_role_against_every_endpoint` there: the matrix stops at its first wrong
  row, so the rows after the notes, those of #1022 and #1027 included, are proven by that run only.
- This report and the last notebook lines are on `task/T-0289-small-server`, after the commit that #1031 took: merge that branch once more, or take the two files.
- Open rows on card T-0280: s5-2 (claude-security reads the bank field and the 403 of the filtered summary), q1019-4 (one answer for "not in your scope" and "unknown").
  On T-0289: no test for an end moved over days of a confirmed sheet.
- Nothing of mine is running. `~/dev/_target-night` is used by another agent.
