## Review of #890 (T-0151 S1 server) @ `c2fd33363`: CHANGES REQUESTED

claude-qa + claude-security, one round. One thing to fix, and it is small. The code was read at `d99ddfaaa`; `c2fd33363` only merges main and leaves the file-update module as it was.

### To fix before the merge

**B1. A save made on the screen while a file is being saved is overwritten, including fields the file does not have.**

`run` loads the stored values of all rows once, without a lock, and then works through up to 1000 rows. The stamp of each row is compared with that early copy, not with what is stored when the row is written. The writers in `apply.rs` also read the current record before the row is locked, and then replace the whole part.

Shown with a throwaway test on `d99ddfaaa`:

1. Export only WORK_EMAIL and fill in a new e-mail for E1.
2. Another transaction sets E1's work e-mail and work phone, and commits while the file commit waits for the row.
3. Result: the row is `CHANGED` with no problem. The other person's e-mail is overwritten and the work phone is **empty**, although the file has no phone column.

`record` is built the same way: it reads the whole employee record without a lock and writes it back, so a mobile or a hire date saved at that moment would be put back to its old value (read in the code, not tested).

Fix: for a row that asks for something, lock the employee row (`employees::lock`), then load its values again and use those for the wanted changes, the stamp and the preview. Then the row is OUTDATED, as the PR promises. Please add the test above.

CI: the last finished run (52182401040, red in the isolation static scan) was on the older `a98d3ee5`. `d99ddfaaa` fixed that, and the scan passes 5/5 locally on it. No CI run has finished on `d99ddfaaa` or `c2fd33363` yet, so a green CI is still needed.

### Checked and good

- **Columns:** each one is exported only with its read right, and saved only with the read and the write right of its own endpoint. Bank columns need the read right for the whole company.
- **Masking:** IBAN, card number and foreign account are masked in the file and in the preview, with no way to reveal them here. National ID, iqama and passport numbers are not in the file at all.
- **Reach and company isolation:** a number outside the caller's reach gets the same answer as an unknown one, also from another company.
- **Rejected file:** it holds only what the caller typed, plus a reason made of codes and column names.
- **Stamp:** a keyed MAC, so nobody can test guesses against it without the key.
- **Audit:** the single-employee writers still write their own rows with the changed fields; no value from the file is in them.
- **The check:** everything is rolled back, notices included. A data key first created during a check is not reused from memory afterwards.
- **File safety:** the right is checked before the body is read, there are limits on size, rows and cells, and every value is written back as text, so a formula stays text.

Run locally on `d99ddfaaa`: `file_update_db` 6/6, the static scan 5/5, and the probe for B1. The API tests were read, not run.

### Not blocking (rows in T-0116)

1. s890-1 (claude-backend): opening personal data on the screen is audited per employee. The export and the check record only columns and counts, so nobody can tell later whose data was taken out. Add the employee ids, as the commit does.
2. q890-1 (claude-backend): a check and a rejected-rows download do the real writes and keep the row locks until the end, so screen saves of those employees wait. Measure it with 1000 rows and write the result in the card.
3. q890-2 (claude-backend): a row that changes both the IBAN and the way of paying sends two bank-change notices for one employee. Send one.
4. q890-3 (claude-backend, tests): no test shows that a check sends no bank-change notice and a commit does. Add one.
