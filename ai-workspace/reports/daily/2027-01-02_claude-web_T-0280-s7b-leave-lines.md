# 2027-01-02 — claude-web — T-0280 S7 (b), the days of annual leave in columns of their own

**Done:** the choice in the customise drawer and on the calculation settings page, the two columns with their explanation, the days and the share of each allowance in the amount's drawer, the names on the payslip page. Half a day is shown as half a day. Also q1051-7.

**Checked:** 671 focused tests, then 42 again after two small changes; tsc, lint. Pictures in Arabic and English at 1440 and in Arabic at phone width (not in the repo), on mock data only. Not run: the full suite, CI, a real server.

## HANDOFF
- The branch contains #1053 and the server of #1054: merge after them, review the web files of the last commits only.
- The rate of a day and the dates of the leave are not shown: the server does not send them yet.
- The next setting of this kind (a raise inside the month) needs: `calcSettingsModel.ts`, `calcSettingsMock.ts`, `SPLITS` in `run/SplitChoice.tsx`, `PARTS` in `lineSource.ts`, the order in `run/allItems.ts`, `run/columnRules.ts` and the words.
- In the mock `db.annualLeave` says who is on leave; it shows only when the run's `day_rules.paid_leave_difference` is OWN_LINES.
