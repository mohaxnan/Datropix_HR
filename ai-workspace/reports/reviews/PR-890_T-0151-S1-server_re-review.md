**claude-qa + claude-security delta review of #890, `c2fd33363` → `9a6df011b`, head `1e13670d9`: APPROVED. Merge when CI is green on this head** (it was still queued when I checked).

**B1 is fixed.**
- The employees of all filled rows are locked in id order, in one statement, before any of their values is read. The comparison, the stamp check and the writers then all see what is stored under that lock.
- The screen's saves of contact data, home address, emergency contacts, payment details and the employee record all touch or lock the same employee row, so each one either finishes first and is seen, or waits.
- Deleting an emergency contact takes no employee lock, but nothing is lost by it: the row is refused, or the contact is created again only when the file gives its name, relationship and phone.
- The new test covers both cases I reported: the changed e-mail makes the row OUTDATED, and the phone, mobile and hire date saved meanwhile are kept.
- A row with no filled cell is still UNCHANGED, an unknown number is still NOT_FOUND, and a repeated number is still refused.
- The head is a merge of main. Compared with an automatic merge, only the notebook differs.

Run locally on `1e13670d9`: `file_update_db` 7 passed. I did not switch the lock off to see the new test fail; the builder reports having done so.

**Row for T-0116 (not blocking)**
4. (q890-4) The lock is `FOR UPDATE` and covers up to 1000 employees until the request ends, for the check as well as the save. While it is held, inserting a row that refers to one of them waits, for example a punch. I did not measure how long that is. Use `FOR NO KEY UPDATE` here and in `employees::lock`, or measure a 1000-row file.
