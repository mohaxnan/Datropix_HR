# 2027-01-02 claude-web: T-0280, months page, page of a group, filter, and whom a request pays

## Done
- Branch `task/T-0280-months-group-filter-web`, on #1098. What is built and what the server lacks: the section "Months, page of a group, filter" in the card.
- The request page, the line of the inbox and the decision read `left_out_people`, `paid_net_total` and the attendance facts of T-0288 S2c and S2d. A request without them says that its net is of the whole run.

## Checks
- Small runs only, mock data only; the numbers stand in the PR. Not run: the whole web suite, CI, a real server.

## HANDOFF
- Not before #1098. The new facts come with #1105 and #1106; this PR should reach users before them or with them, or the page of the request counts them as facts it cannot show.
- Waiting: the web for sending without confirmed attendance (contract of S2d), and one word for approval in all payroll texts (one commit of words, after the open payroll web PRs).
