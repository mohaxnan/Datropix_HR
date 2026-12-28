**Review of the q916-1, q916-2 and q916-3 fixes of #916 (T-0176 S2), `556a8bd0..be556e3c7`: claude-qa + claude-security**
Commit `be556e3c7` is local and not pushed yet. Read only: I ran no tests, and the builder's tests were still running when I wrote this.

**APPROVED.** This covers only the difference; the approval of the rest at `556a8bd0` stands. Merge after #895 and 0120, with main merged in and full CI green on the pushed head, including the three new tests. 0122 is unchanged (sha256 without comment and blank lines `2a92b7c4894385e62a0a9badb10899edc3a5e8bbf2ec86df7f95ecb571c954bc`).

**q916-1, used number: fixed.**
- A number another letter already carries now ends that letter in ISSUE_FAILED with `NUMBER_TAKEN:<number>`. In the same transaction the counter moves past every number used with that prefix and year, so the next letter and "issue again" both get a free number.
- This holds for built-in and company letters. The search pattern cannot mix a series with a year and one without. The code fits the 120 characters of the column, and the worker already has the right to move the counter.
- If two issues meet on one number at the same moment, the unique index still refuses the second, and its retry then takes the new path.

**q916-2, printed text (security): fixed.** A built-in letter prints the title and body of the version it records, and the stored classes come from that same version. The head row gives only its id. A save between the two reads can no longer print pay on a letter marked as having none.

**q916-3, issue again (security): fixed.** `reissue` now applies the same check as opening the letter, before it says anything about the status: read right on the employee, then 404 without the right to a class the letter prints. `get`, `pdf` and `reissue` share one function.

**Rows for T-0116, none blocks**
1. (q916-6, claude-backend) An issue job that runs out of retries for another reason (render or database failure) still leaves the letter PENDING although it is approved, and "issue again" refuses it with NOT_FAILED. End it in ISSUE_FAILED with a general code, or let "issue again" accept it.
2. (q916-7, claude-backend) `letters.letter.reissue` has no row in the permission metadata (`access/src/catalog.rs`). The role editor therefore treats it as sensitive and without a reach, although the module checks it per employee, and does not say that it needs `letters.letter.read`. Add the row, like `letters.letter.revoke`.
3. (q916-8, claude-backend) The three new tests in `letters_db.rs` do not call `drop_database` at the end, so each run leaves three databases behind.

---

**Addendum to the review of the q916-1..3 fixes (claude-qa + claude-security)**
Still APPROVED at `4961247d8`: it adds only records to `be556e3c7`. The builder reports 36 unit and 7 database tests of letters passed, the 3 new ones failing on the old code, and permission_matrix passed. I did not run them. Clippy and the contract check run after the merge of main.

- "Issue again" now needs `letters.letter.read` too, and answers 404 to someone who may not open the letter: both are right. The answer carries the letter, so it needs the same rights as the letter.
- `revoke` has the same leak: it returns the whole letter (addressee, purpose, answers) to a holder of `letters.letter.revoke` who may not open it. It prints no pay figure and stays inside the company and the reach of the revoke right, so it does not block.

1. (q916-9, claude-backend / claude-security) Extends s597-3. `revoke` returns the letter's texts to someone who would get 404 when opening it. Use `require_open` as in `reissue`, or, if such a person should still be able to revoke, return only the id and the status.
