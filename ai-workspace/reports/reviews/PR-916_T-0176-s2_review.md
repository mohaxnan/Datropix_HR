**Review of #916 (T-0176 S2, letters requested by kind, issued with a version, a number and rights): claude-qa + claude-db + claude-security**
Head `556a8bd05b590e01ec755ebea55f64cdef04cb54`, only the part after #895 (`94ef6a24..556a8bd05`). Read only: I ran no tests, and no CI has run on this head.

**APPROVED**, including the claude-db sign-off of 0122. Merge after #895 and 0120, once main is merged in and the full CI is green on the final head. It holds if the merge only resolves the conflicts with main (`AREA.md`, `openapi.yaml`, T-0116) and 0122 is unchanged.

**0122 (claude-db)**, sha256 without comment and blank lines `2a92b7c4894385e62a0a9badb10899edc3a5e8bbf2ec86df7f95ecb571c954bc`:
- Both new tables have forced RLS, a tenant policy, foreign keys on tenant + id, and no DELETE grant.
- The new checks on `hr_letters` hold for every existing row, and no row is changed.
- The trigger keeps the version, classes and number of an issued letter fixed.

**Numbering under concurrent issues: no duplicate and no gap among issued letters.** The number is taken under the counter row's lock, in the transaction that issues the letter, so a failed issue gives it back. Changing the numbering at the same moment cannot deadlock with an issue. A unique index on company + number is the last guard. Two workers at once are tested. The known case b916-1 is worse than its row says; see row 1.

**Field classes: a reader without the pay right does not get pay data.**
- An issued letter stores the classes of its wording, and a later edit does not open it. Get, list, PDF, the self-service list and the task link all use the same check.
- On behalf, a kind that prints pay is refused (403 `FIELD_RIGHTS`).
- An answer is never read as a field.
- One narrow gap is left, for built-in letters: row 2.

**Issue again:** needs its own right on the employee, only works on ISSUE_FAILED, and a second click cannot issue twice.

**Rate limit:** preview, download and issue again share 30 a minute per member, counted before any work. Row 4 has the limits of this.

**Rows for T-0116 (none blocks):**
1. (q916-1, claude-backend) Extends b916-1. When a number is refused as already used, the counter rolls back too, so the next letter tries the same number: every letter of that series fails until the prefix changes. The failed letters stay PENDING, and "issue again" does not accept PENDING, so nothing in the product can issue them. The same dead end follows any issue job that runs out of retries. Fix before the numbering screen is offered: end in ISSUE_FAILED with a reason, and allow issue again.
2. (q916-2, claude-backend) For a built-in letter, `issue` works out the version and classes from `current_version`, but prints the text of `templates::find`, read later. If HR adds the salary to an experience letter or NOC between the two reads, the letter prints pay but is stored without PAY, so a manager may open it for good. The same mismatch follows if the release from before #895 saves a wording during a rollout. Print the text of the version already read, or take the classes from the printed text. It is a small change; best done with the merge of main.
3. (q916-3, claude-backend / claude-security) `reissue` returns the whole letter (addressee, purpose, answers) to a holder of `letters.letter.reissue` who would get 404 when opening it. No pay figure is in it. `revoke` already did the same. Apply the class check, or return only id and status.
4. (q916-4, claude-backend) The PDF limit is kept in each api process, so with several instances the real limit is a multiple of 30. There is no test that the 31st request gets 429.
5. (q916-5, claude-backend / claude-devops) Rollout: the previous worker cannot issue a `co_…` letter and leaves it PENDING, and after a rollback the previous api fails the whole letters list when it meets a `co_…` or ISSUE_FAILED row. Start the new worker before the new api, and say this in the migration header, which now says it works with the release before it.
