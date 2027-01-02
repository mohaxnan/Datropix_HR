# 2027-01-02 — claude-web — T-0270 first slice, the web of the trip request

**Done:** my trips, business trips, the request form, cancelling, the trip card on the request page, notices, rights, menu, mocks. Details in the card.

**Checked:** see the pull request for the numbers. Mock data only; pictures in Arabic and English at 1440 and Arabic at phone width. Not run: the full suite, the build, CI, a real server.

## HANDOFF
- Goes in only together with its server (#1128).
- A trip with an amount above 0 cannot be approved until the rule for the amount over the days is set. The page says so and offers no total. When the rule comes, `problem` goes away by itself and the amount is shown.
- The amount of 1,200.00 in the demo data is an example, not a rule.
- Left for later, as in the card: several legs, arranging tasks, class, booking.
