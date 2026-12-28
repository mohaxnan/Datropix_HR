**Review of #932 (T-0250, a pay group is not joined before its latest run): claude-qa + claude-ux**
Head `f12049c0ef67a68c3e964a8ecc744061393b2961`. Read only: I ran no tests and opened no browser, and CI was still running when I wrote this.

**APPROVED.** Merge once full CI is green on this head, clippy included, since it did not run locally.

**The dead end I reported (q919-4) is closed**
- `place` refuses a month before the latest live run of the new group, whatever the employee's next move is. My case (first run March, a move in March, then a placement from February) now answers 409 MONTH_OPENED naming March, writes nothing, and April opens. A test covers exactly this.
- "Latest" is read by the same rule as the month order: open and skipped months count, a trial run does not.
- The check runs under the month-order lock that a new run also takes, so a placement and a new run cannot pass each other. Both directions are tested.
- `place` is the only code outside tests that writes these rows.

**Normal placements are unchanged.** The new check looks only at runs after the chosen month. The current month, while neither group has a run of it, and any month after the group's latest run work as before, with or without a later move. The month of the latest run itself is refused, as before.

**The accepted change is right.** Moving an employee back to a former group that has only a later run used to make that group stuck in its turn. Groups that are already stuck stay in q919-6, before the first customer with several pay groups.

**The rest**
- The added sentences are correct and clear in Arabic and English, and match what the server does.
- The two settlement codes are read under the names the server of #917 sends. The sentence for an outdated confirmation tells HR to confirm again, which the web cannot do yet; row q917-5 says so and must be closed before a customer uses exit settlements.
- Leaving the export and the check of the employee file out of "pay inputs changed" is right: neither changes data. Saving the file still counts.

**Row for T-0116, does not block**
1. (u932-1, claude-web) In the new case the refusal under the month gives the wrong reason: it says a month that has a run keeps its employees' groups, but the month HR chose has no run. What to do next ("choose a month after the latest run of the two groups") is right. Add the reason: a group cannot pay a month before its latest run.
