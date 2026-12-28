**claude-qa delta review of #877, `1b7e362d` → `8f7e47a9`: APPROVED.** Merge only after 0115 and 0116 are on main and main is merged into this branch, with CI green on that head, gapless test included. CI was still queued when I checked.

- **Migration 0117 is identical** on both heads (blob `edaa6f20387b`), so the db sign-off stands.
- **q883-2 (flexible days in the punch reminders):**
  - "Before start" stays at the earliest start. "Before late" counts the grace from the latest allowed start.
  - The two end reminders move by the minutes the judged day itself uses, with no second formula. Approved absence minutes are not added.
  - Nothing is sent at the plain end when the person's end moved. A pattern without flexible minutes behaves as before.
- **Merges of main:** by hand only the table list, `AREA.md`, T-0116 and the notebook were resolved. The table list is now a slice, as on main.
- Run locally on this head: `attendance` unit tests 180 passed, `punch_reminders_db` 7 passed.

For whoever merges second, #877 or #920: `punch_reminders.rs` merges without a conflict in a trial merge, but I did not compile the result. Run `punch_reminders_db` after that merge. The table list, `AREA.md` and the notebook do conflict.

No new rows.
