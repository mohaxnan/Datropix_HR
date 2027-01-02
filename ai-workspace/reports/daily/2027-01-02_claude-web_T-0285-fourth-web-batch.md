# 2027-01-02 · claude-web · T-0285 · fourth web batch

**Done:** joined with merge commits on main `b905bb347`, branch `task/T-0285-fourth-web-batch`: #1183 (`b8286a2c2`), #1178 (`de8e42fb2`), #1189 (`7eb4283c7`), #1188 (`7d9158525`, payroll words in four parts). Own commit: q1178-7, `095168cb1`.

**By hand:** in #1183 the notebook. In #1178 the notebook, the card T-0255, the approval path editor (main's version of #1164 kept, the test of #1178 renamed to its fields) and the uses of a group (links and words of #1178). Reviewed at `bd6641d97`: approved. #1189 and #1188 joined without a conflict.

**Checked**
- At `3140394cb`, before #1188: type check, lint of the changed files, 2595 tests of the touched areas, i18n 34.
- At `634f0b239`, with #1188: type check, lint of the changed files, the payroll words tests (5) and i18n 34. The run of the payroll, loans, approvals, app and groups tests was stopped before it gave a result, because the battery fell below 30 %.
- Not run: build of the joined head and its size limits, full suite, CI, a real server.

**HANDOFF**
- A payroll page that shows words of another part must import that part; `src/modules/payroll/words/words.test.ts` prints the line to add. Run it after every later join that touches payroll.
- Server part open from #1178: an open check-in end becomes 240 minutes on every save. It needs a card.
