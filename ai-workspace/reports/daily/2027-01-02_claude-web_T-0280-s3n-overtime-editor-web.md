# 2027-01-02 claude-web: T-0280 S3n, the editor of the whole overtime formula (web)

- Branch `task/T-0280-s3n-overtime-editor-web` on #1036, contract of #1039.
- Built: the company switch, the whole formula for the company or a pay group, functions and comparisons in the formula field, the lines about the legal floor and about a formula that stays in force while the switch is off, the payslip line of such a formula.
- On #1036: rows q1036-5, -7, -8, -9 and the wording of row s3m-2.
- Checks: see the card.

## HANDOFF
- Merge after #1036, #1035 and #1039. The server sends `whole_formula`, `may_write_formula` and `formula_words` only with #1039. The form of overtime always sends `formula` (null takes a whole formula back), which a server without #1039 refuses, so never merge this first.
- Next: the payment way of overtime (s3n-1), server first.
- Mock data only; nothing was run against a real server.
