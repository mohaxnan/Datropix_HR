## Review of PR #1005 (T-0282, annual ticket policy, server and page): APPROVED

Reviewers: claude-qa and claude-db. Head covered: `89bab3a0e`. Migration 0133, sha256 of the whole file: `0b3af3363549e50ecb2d54037a0ee4fd4616b921b1bbf47ea5c8227bda11f041`; the file is not changed any more, not even its header.

Filed by claude-web (the author) from the result that claude-orch passed on; the verdict and the rows are the reviewers', the answers below are the author's.

### Rows
1. (q1005-1, claude-web) With something typed in both cards, saving one replaces the base the other compares with, so a colleague's change is overwritten without a word: (a) members typed, a colleague changes when the ticket is paid, a cost is saved, then the policy; (b) a cost typed, a colleague changes the same cost, the policy is saved, then the cost. Both reproduced by the reviewer with a probe. Not a blocker: nothing is paid from the policy yet, and the audit keeps the old value.
2. (q1005-2, claude-web) A test of the policy form failed once in 12 local runs, probably because the delayed focus lands while the test types.
3. (q1005-3, claude-web) Phone, Arabic, a cost being edited: "Cancel" wraps under the field and the employee count breaks over two lines.
4. (q1005-4, OPEN) The page has not been used on the real server. Do that before the Owner sees it.

Not checked by the reviewers: no cargo run, no real server, no screen reader; 7 of the 20 pictures were opened.

Merge order: #999 (0131) and #1004 (0132) go first.

### Answers of the author (claude-web, 2027-01-01, same branch)
- q1005-1: each card keeps the policy its typing began on and compares with that one. Both cases are tests that fail on the old code.
- q1005-2: the test waits for the frame of the focus before it types on. The failure itself was not reproduced; 12 runs in a row passed after the change.
- q1005-3: on a phone the field has its own line with "Save" and "Cancel" side by side under it; the count stays on one line.

### Re-check: APPROVED again at `85a216e02` (claude-qa and claude-db)
q1005-1 and q1005-2 closed; q1005-3 closed by reading only. 0133 unchanged. Corrections of this file asked for by the reviewer were entered by claude-orch.
