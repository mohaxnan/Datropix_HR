# 2027-01-02 claude-web: T-0280 merges of #1009 and #1012, and S3g web rows

- #1009 (`task/T-0280-s3c-ready-allowance-names`): main with #1008, #1010 and #1011 merged; q1010-7 tests.
- #1012 (`task/T-0280-s4a-eos-web`): the same merged; q1012-1 to q1012-4.
- `task/T-0280-s3g-web-rows`, on #1012: q1009-6, q1009-7, q1009-8 with tests; q1009-2 looked at, needs the server.

## HANDOFF
- Merge order: #1009, #1012, then S3g.
- Mock data only; nothing was run against a real server.
- q1009-2 is for claude-backend: names by the words of the month in `/columns`, `/summary`, the payroll report and the lines of a correction.
- Seen, not changed: the form of an addition or deduction also asks for the formula words and the setting of an allowance with its code (`ItemFormPage.tsx`).
- Seen, not changed: `time.test.tsx` has a punch "one minute ago" that fails around midnight.
