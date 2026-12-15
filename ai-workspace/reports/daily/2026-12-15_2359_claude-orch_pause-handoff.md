# Pause handoff — claude-orch — 2026-12-15 evening

The Owner asked to save the state and pause. Start here when he says to continue. Nothing below may be merged before that.

## On main (d12c680c)
#399 T-0169 sick pay tiers · #400 and #402 roadmap 1.1, spec 15, cards T-0180 to T-0182 · #403 T-0168 backend
(recalculation guard, pay history, handover sheet, migration 0037) · #404 T-0111 F0 local file storage.
The Owner's demo still runs the older build cf7bbbde; none of the above is on it.

## Open PRs, in merge order
| # | PR | Head | State | Next step |
|---|----|------|-------|-----------|
| 1 | #406 T-0168 web | ff325d4a | CI red: only `contract`. Not diagnosed; it started before #403 was merged, so the missing server code is the likely cause | Merge main in, CI, one review (also the Arabic texts), merge |
| 2 | #401 T-0171 parts 1 + 2 | d0b14889 | CI red on the gapless migration test (0038 without 0037). The `rust` job stopped there, so its DB tests have no result yet | Merge main in (0037 is there now), regenerate the client, CI, join part 3 |
| 3 | #405 T-0182 no-punch month | f886599a | CI was still running; never reviewed | Merge main in, CI, review. The web must add the warning texts |
| 4 | #407 T-0149 part 1 (draft) | 3fcfe0d7 | CI red: ar / en labels missing for `time.sheet.review`, `.manage`, `.confirm`; gapless test (0039). DB tests have no result yet | After 0038: merge main in, add labels, CI, review |

## Unfinished work, saved and pushed as WIP
| Branch | Commit | State |
|--------|--------|-------|
| task/T-0111-f1-files-crate (worktree be-t0111) | a40ab7ff | Early: migration 0040, config and storage code, sample files. No tests, no contract, never compiled. The private-paths guard refuses the invented `samples/sample-receipt.pdf`: build that sample inside the test instead |
| task/T-0171-web (worktree web-t0171) | 05f75cf5 | Screens, mocks and texts for the department head partly written; no test result, no report |

Reserved migrations: 0038 T-0171, 0039 T-0149, 0040 T-0111. Contract files: one card at a time. Next free card: T-0183.

## After the merges
1. Update the demo to the new main (first start downloads about 300 MB; measure the storage memory against its 256 MiB limit).
2. Test on it: deduction from the employee file, recalculation notice, handover sheet as PDF and Excel, previous salaries, in a browser and at phone width. None of this has been seen outside automated tests.
3. Give the Owner the steps of spec 14 §8.
4. Then T-0180 (free name, column per named item) and the rest of the roadmap order.

Keep in mind:
- T-0149 part 2b must refuse to reopen a month whose difference was already used in a later sheet (double payment).
- `payroll.attendance_difference_recovery` is missing from spec 15 §8.
- Review findings q399, q400, q402, q403, q404 are in T-0116. q403-3: claude-db look at migration 0037 is still open.
- The permission study (T-0181) waits: claude-jisr needs the Owner to sign in himself, in that session.

## Questions open to the Owner
1. Who approves payroll? Recommended: HR officer prepares, HR manager approves; with one HR person the account owner approves.
2. May an HR officer change a salary? Today yes. Recommended: no.
3. One calculation and approval, then several paydays? Recommended: yes.
4. Who may be paid in cash? Recommended: bank for all, cash as an exception with a reason.
5. Attendance sheet: close at month end and pay after it? May HR recover a difference from a later salary? Recommended: yes to both, the second one by one after telling the employee and a legal check.
6. Malware scanner on the server: ClamAV (free, GPL-2.0, vendor asks for 3 GiB). Not urgent; needs his approval and an ADR.
7. Empty templates of the bank file and the accountant's file, without data.

## Not touched
Older worktrees with leftover changes (db-t0091, orch-r283, qa-review, qa-t0118w, sec-362) and the main checkout's eight
uncommitted record files from earlier sessions. Look before deleting any of them.
