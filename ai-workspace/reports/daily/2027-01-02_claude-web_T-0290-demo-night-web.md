# 2027-01-02 — claude-web — web faults of the demo test (T-0290)

Branch `task/T-0290-demo-night-web`, from dcf629789 (fifth batch).

**Done**
- Pay group page: one press saves the cut-off, the pay day, the attendance card, the payslip sharing and the calculation, one after the other. What the server refuses is named beside the button. Leaving with a change asks first.
- The same question before leaving: company calculation settings, settings sections, email, alerts, role, phones of a place, new hire, company profile.
- Settlement request: the additions paid by hand outside the settlement, in words with the amount.
- Attendance settings: a name and an explanation for the approval of the sheet; "confirmed sheet only" says what really happens (a warning and an explicit yes), in three places.
- Settlement: says that the sheet was confirmed after the last calculation, and offers to calculate again.
- Ticket cost: can be emptied. Trip without a policy: no policy amount is named. Destination with zero amounts: a notice.
- Closed leave change: the approver reads why it is closed. Past transfer day: said at its field.
- Words: one word for deductions, counted years, months and days, a comma, law articles in Arabic, the first insurance note in Arabic, "request details" once.

**Checked:** see the card and the pull request. Mock data only.

## HANDOFF
- Merge with or after the server part: an older server answers 400 to an emptied ticket cost.
- q1207-3 (sending a run that only may be out of date) is not in this branch: the server will name the kind, the run page's author builds the web part with the group menu.
- #1200 changes two of the settlement files too; expect a small join there.
- Not done, with reasons: rows "Left for later" of the card.
