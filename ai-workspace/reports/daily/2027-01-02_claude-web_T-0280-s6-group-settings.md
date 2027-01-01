# Daily report — claude-web, 2027-01-02 (T-0280 S4c review, S6)

## Done
- #1016, loan policy of a legal entity: rows B1 and q1016-1 to -8 of the review (but -6, which stays), head 3a1fb1772.
- S6 on `task/T-0280-s6-group-settings-web`: create page (W1), exempt employees (W2), people of a group (W3). Cards T-0284 to T-0289 and one issue for the server.

## Tests
See the pull request. Mock app in Arabic and English, 1440 and 390 wide: no console error, no sideways scrolling.

## Not checked
- A real server. Ending an exemption that began before a locked month is refused there (T-0289, from reading the code).
- A company with more than 3,000 employees: an exempt one after that stands without his details.

## HANDOFF
- #1026 lands after #1016, which is merged into it. W4 and the review rows are in.
- When T-0289 is merged, the two texts `paySettings.exempt.endErr` go: the server then ends such an exemption.
- T-0284 adds a second kind of exemption to `paySettings/exempt/`: the texts there say today's kind takes overtime too.
- Nothing is half built.
