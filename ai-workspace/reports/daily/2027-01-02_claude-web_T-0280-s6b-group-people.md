# 2027-01-02 — claude-web — T-0280 S6b, the people of a pay group

**Done:** seven filters in the list and in the picker, the reasons why somebody cannot be moved, the month limit, the link to the additions with its group.

**Checked:** focused tests, tsc, lint. On mock data only. Pictures in Arabic and English at 1440 and in Arabic at phone width (not in the repo).

## HANDOFF
- The branch contains S7a, #1049 and the server of #1048 (with #1035): merge after them, review the last commits only.
- A filter by outsourcing company waits for the decision on outsourced people.
- `FilterDrawer` takes its own list of facts now (`facts`, `folded`); `ActiveFilters` is the line of what is filtered, for any list.
