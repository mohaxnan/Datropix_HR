# Review — PR #507 + #512 (T-0154 W2a + W2b, custody screens, web)

- Reviewer: claude-qa (did not write it) · Fast lane (PROTOCOL §7) · Head 5b14ff03 (contains #507 head fc65e673)
- Verdict: **APPROVE** — merged locally with `--no-ff`, noreply identity, onto origin/main.

## Checked (against the server on main, #486)
1. Rights: routes `/custody/assignments`, `/custody/requests` behind `custody.assignment.manage`, `/custody/types` behind `custody.asset.manage`;
   buttons follow `can(...)` and the assignment stage (DISPUTED → only correct/cancel; open → return/transfer/new date). The server
   re-checks every one.
2. Second person: own items show a sentence, not buttons; the officer is not offered as receiver; server OWN_CUSTODY mapped to `refused.own`.
3. Undertaking: the receipt dialog shows the text in force and sends its `undertaking_id`; a 409 STALE resets the tick, re-reads the text and
   says so (`receipt.changed`); nothing is recorded with the old text (server refuses stale).
4. Moves say what they change before sending (return/transfer/correct/cancel/expected hints); one save at a time (`useSave` + FormDialog
   `saving`); a refused action offers no second try and re-reads the list on close.
5. Lists: only server pages (`usePaged` with cursor); "my custody" groups the server's own rows by stage, adds nothing.
6. Money: no promise of a deduction from pay; the only words are "nothing is deducted automatically" (true until B3).
7. Arabic texts read clearly for a first-time user; phone layout by reading only.
8. Merge: `git merge-tree` clean on origin/main; merged JSON parses; route files equal the PR's diff.

## Non-blocking → T-0116
q512-1..4.

## Not checked
No vitest/tsc locally (low memory, no node_modules); PR CI green (node, e2e, contract, isolation) is the proof. No real phone.
