# 2027-01-02 — claude-web — T-0290, the web of settlements and exit cases

**Done:** all webs of the card are in one branch, `task/T-0290-settlement-web-joined` (#1139), together with the joined servers and the
payroll webs: payment of a settlement, exit case form, list and page, rules, changes by hand, attendance review, earlier months, settings
tabs with formulas, exit list. On top of it, in its own branch `task/T-0290-differences-web` (#1144): the changed attendance days of a leaver
in his settlement.

**Checked:** the card, section Evidence, and the two PRs. Mock data only. Not run: CI, a real server.

## HANDOFF
- #1144 is built on the contract of #1142, whose server was not compiled yet: compare again when it is. It does not belong to #1139.
- Left for the server, in the card: what is still open after a payment (q1139-1, comes with #1142), overtime that still waits (q1139-3).
- Later: leave settlements with their leave settings; the sentence about the last salary goes when the settlement takes that salary in.
