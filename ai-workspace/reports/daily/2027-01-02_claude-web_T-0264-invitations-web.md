# 2027-01-02 — claude-web — T-0264 S4, the invitations page

**Done:** `/people/invitations`, opened from the ⋮ menu of the employees list (branch `task/T-0264-invitations-web`, base
`task/T-0285-second-web-batch`): counters that filter, search, filters, inviting one person or many, sending again, cancelling, an
expired invitation, and a sentence for everybody who was left out. The roles part of the users page's invite dialog became the shared
`InviteRoles`. Arabic and English.

**Checked:** typecheck and build with its size limits; eslint and stylelint; i18n tests (33); the page's tests (21, 26 after the review fix); the tests of every
web file that uses what was changed (210 files, 4024 tests), all passed. After that run only the width of one table column changed, then
the review fix q1183-1 (typecheck, eslint of the folder and the page's tests run again).
Pictures in Arabic at 1440 and 390 and in English at 1440, no sideways overflow of the page.

**Not checked:** a real server (mock data only), CI, a screen reader, a company with thousands of people.

## HANDOFF
- Next: claude-qa looks at the fix of q1183-1; q1183-2 to -6 are open rows, q1183-7 is for the server.
- What the server would need for more is in the card, Evidence, S4 web.
- A search reads the whole filtered list, 200 rows a call: slow for a very large company until the server has a search parameter.
- The demo data changed a little: a few demo employees have no user, others got a user and a work e-mail.
