# 2027-01-02 — claude-web — T-0297, the pages of the flight ticket requests

**Done:** asking for the tickets of the year (own, and for an employee), own and staff lists, the card in the approval request, cancelling,
and the words in approvals, notices and pay items. Branch `task/T-0297-ticket-requests-web`, on the second web batch.

**Checked:** see the card. Mock data only. Not run: full suite, CI, a real server.

## HANDOFF
- Merge after the ticket server (#1151): the pages call it, and one role test reads its catalogue.
- Calendar year, one request a year, no waiting time and the full cost for a family member are our choice for now (card, q297-1). The pages
  take all of them from the server; the texts name only the one request a year and that no length of service is checked.
- Later: a condition on "a ticket of this year was paid" in the task rules needs a yes/no field there.
