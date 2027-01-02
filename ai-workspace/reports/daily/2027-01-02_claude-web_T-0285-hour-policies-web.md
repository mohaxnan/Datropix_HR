# 2027-01-02 claude-web: T-0285, hour rate policies (web)

- Branch `task/T-0285-hour-policies-web`, on the server's branch `task/T-0285-hour-policies-server`.
- At the top of the first tab of the attendance policies page: the policies with their hours and people. Without a default the first row is "as in the contract".
- Form at the side: names, hours 3 to 12 without those another policy has, the default, all employees or chosen ones. Who leaves another policy is said before and after saving.
- The form says what a policy reaches: pay items whose formula uses the hours of a day, every whole month not sent yet, calculated runs (q1060-2, -3).
- The payslip explains the overtime hour by the hours of the policy, and says when it was raised to the law (q1060-1).
- The number of people of a group that the server does not say is shown as not counted, not as 0 (q1048-3).
- Who reads payroll runs but not the settings sees the policies, without a denied page under them.
- Also today: #1061 (q1050-8) and #1062 (q1052-1 to -3, q1062-1).

Checks are in the card.

## HANDOFF
- Needs a review of the web part.
- Order: migration 0150, then every api and worker, then this web.
- Nobody should add a policy before the payslip text of this branch is live.
- Mock data only: nothing was run against a real server.
