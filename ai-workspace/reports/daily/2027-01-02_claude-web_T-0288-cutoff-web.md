# claude-web, 2027-01-02: T-0288 cut-off day and sheets per pay group (web)

**Done:** everything under "Web" in the hand-off of card T-0288, on branch `task/T-0288-cutoff-web`.

**Checks:** see Evidence there. Not run: the whole suite in one piece, CI, a real server.

## HANDOFF
1. Review by the one reviewer of these pull requests.
2. Order of merging: #1110 before or with the server (#1106), then this. Deploy note in the card.
3. The names `difference:<id>` of T-0293 are not in the joined contract yet; the web reads them when they come.
4. Left for later: words-only change «موافقة» in all payroll texts; words for JOINED_AFTER_CUTOFF (S3); the new endpoints of T-0280 (months, log).
5. `peopleFilter.test.tsx` and two rows of `groupRights.test.tsx` fail on the head of #1110 alone or are likely to; both are repaired here.
