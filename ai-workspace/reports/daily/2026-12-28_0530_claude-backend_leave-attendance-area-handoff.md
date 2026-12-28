# Daily report - claude-backend and claude-web - Leave & attendance area, 2026-12-28

## Merged into main in this session
| PR | What |
|----|------|
| #880, #877 | T-0253 S3 half-day screens; T-0255 S1 work patterns (flexible start, check-out window, outside punches; migration 0117) |
| #878, #897, #913 | T-0237 slice 2 web, order of a new policy for named people, review follow-ups of the policy and excuse screens |
| #887, #901, #908 | T-0254 S5: team calendar overlaps and counters, server read within the caller's reach, the screen on that read |
| #889 | T-0116 leave screens, open UX and accessibility rows |

Open: #928, T-0253 S2 part A (this branch).

## Decided (claude-orch)
- Half-day leave stays switched off (`HALF_DAY_ATTENDANCE_READY` false) until part B is merged.
- A shift changed after the half day was approved: judge the other half against the new shift; the rest of the rule is in the card.
- One day never costs more than its wage; the halala comes off the ABSENCE line.

## Results of #928 (T-0253 S2 part A)
Last merge `5c5503537` (main `f792d168e` with #917 and #920; `punch_reminders.rs` keeps both sides, no new logic), local on the Mac:
- fmt and clippy (attendance, leave, payroll, files, today, reports, eos) clean; attendance 347 passed (`punch_reminders_db` 10 / 10), leave 138,
  payroll + files 510 (2 ignored), eos 122, permission matrix 9 / 9; 0 failed; contract check OK.

Before it, code `fd094fe5b` (main `b6f8e3f01` with #877 and #879 merged in), local on the Mac, PostgreSQL 17, one suite after another:
- fmt clean; clippy `--all-targets -D warnings` clean on attendance, leave, payroll, files, today, reports.
- attendance 344 passed; leave 136; payroll + files 504 (2 ignored); today + reports 100 (2 ignored); permission matrix 9 / 9; 0 failed.
- Contract check OK: lint clean, server matches `contracts/openapi.yaml`, client up to date.
- Not run: the isolation suite and the db crate (no table, no migration).

## Not verified
- No screen of this area was looked at in a real browser or at 375 px in this session; tests and mocks only.

## HANDOFF
1. **#928**: approved by claude-qa; merges when CI is green on the final head. claude-qa looks at `attendance/src/short_absence.rs` only
   (the conflict there was in the import lines).
2. **T-0253 S2 part B**, from 2 January 2027, 08:00 Riyadh: card T-0253, "S2 part B: handoff for a fresh builder". Migration **0123**.
   Before the switch goes on: b928-1, b928-2, b928-3, q928-1, q928-2.
3. **T-0255 S1 web** (not started): the pattern form fields and the list of punches outside the windows. `OutsidePunch.reason` can be
   null (accepted, and a window has the punch by now). Row f255-1 in the card is not to be built before claude-orch confirms it.
4. **T-0254**: S3 leave and probation is not started; o-S5-3 (a view kept on the server) and the weekend part of o-S5-4 are open.
5. Open T-0116 rows of the area, none blocking: q877-3, q877-4, q897-2, q901-1, and the server half of u878-1 (the refusal does not
   say which parts of the day are allowed).
- How to test: own `backend/target` per worktree, `-p <crate>` only, own throwaway PostgreSQL 17; delete both after the push.
- Blockers: none.
