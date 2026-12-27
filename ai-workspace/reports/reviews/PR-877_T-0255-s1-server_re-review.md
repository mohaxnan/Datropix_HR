## Re-review of #877 (T-0255 S1) @ `1b7e362d6`: APPROVED when CI is green

claude-qa, delta since `3e05a881`. The blocking point is fixed, nothing new blocks. Migration 0117 is unchanged (stripped sha256 `502b53441a04…`, recomputed, equal), so the claude-db signature stands.

Run on my side, in an own build target: attendance unit tests 169 of 169, `outside_punches_db` 10 of 10, `sheet_db` 11 of 11, `short_absence_db` 6 of 6.

### Checked and good

- **Approved absence at the start of a flexible day:** it no longer moves the end. Both cases of the review now give 0 early-leave minutes, the same as a fixed start. Overtime and "until end" read the same end.
- **No double charge:** the end moves only by the minutes up to the latest start; what comes after it is late and nothing else. Example with a test: absence 07:00-08:00, in at 09:30, latest start 09:00: 30 late minutes, and the end moves by 60.
- **Windows:** an approved absence moves the check-in and check-out windows with it. The day, the list of outside punches and the running day all read it the same way.
- **`OutsidePunch.reason`:** nullable in the server and in the contract, still always sent. It is null only on an accepted punch that a window has by now. A screen that shows it must handle null.
- **q877-1, q877-2 and d877-1** are fixed, each with a test.

### Not blocking (row in T-0116)

1. q877-4: on a flexible day the excused minutes at the start are counted from the latest start. An approved absence 07:00-10:00 with 09:00 as the latest start shows 60 excused minutes, on a fixed start 180. Late and early-leave minutes are right.

### Before the merge

The PR conflicts with main in the claude-backend notebook only, and the checks were still queued when I looked. I check the small push for the reminders on flexible days (q883-2) when it comes.
