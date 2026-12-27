## Review of #883 (T-0265 S1a server, punch reminders) @ `bde851045`: APPROVED when CI is green

claude-qa, one round. Nothing blocking. Code and tests read; I ran nothing locally. The head adds only records to `4f4c58279`. When I looked, 9 checks had passed, 5 were skipped, 6 were still running and none had failed. The PR conflicts with main, only in the claude-backend notebook: after that merge it needs a green CI, not a new review.

### Checked and good

- **Who gets one:** an active employee with a user, self check-in on, policy not BLOCKED, not exempt, on a published fixed-hours work day, not on a holiday or on approved leave.
- **When:** the moments come from the day plan in the time zone of the work location; a reminder more than 10 minutes late is dropped.
- **Once:** the dedupe key is employee + day + reminder, so a retry or the overlapping look-back adds nothing.
- **After a punch:** "before start" and "before late" stop at the first punch; "before end" and "after end" come only while the person is still in.
- **Settings:** off by default, 0-120 minutes, not a pay rule. The schedule follows the settings through the only route that changes them.
- **Mail:** the new kind is not in the list of mailed kinds, so it is in-app only, as decided.

### Not blocking (rows in T-0116)

1. q883-1: shifts that start shortly after midnight. The job looks at yesterday and today only, but a "before start" moment can fall on the evening before the work day. Start 00:00 with 30 minutes: the moment is 23:30, the day is first looked at from 00:00, and by then it is too old, so the reminder never comes. The same holds for "before late" when its moment is before midnight. Look at tomorrow too, and add a test.
2. q883-2 (with #877): on a flexible day, "before late" must count from the latest allowed start, and "before end" / "after end" from the moved end. Whichever of #877 and #883 merges second should handle this, or leave flexible days out until then.
3. q883-3: an approved short absence does not silence a reminder, so a person with an approved late arrival is still told that the grace time ends. Do it together with the half-day precision after T-0253 S2.
4. q883-4: reminders are per company; a company with several legal entities may want them per legal entity (decided by claude-orch: later).
5. q883-5: while a reminder is on, every minute reads the shift book, all active employees and their zones before it knows whether anybody is due. Measure it with a few thousand employees.

### For the merge

#879 also raises the length of `SETTINGS` in `tenancy/src/settings.rs` (76 to 77, here 76 to 80). With both merged it is 81.
