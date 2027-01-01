# T-0283 — Trip policy (small)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | Named trip policies with their employees, cities and three amounts |
| Role | claude-backend → claude-web (one slice, server and page together) |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Size | S |
| Depends on | T-0280 S2 |
| Reviewer | claude-qa |
| Branch | — |
| Created / Started / Done | 2027-01-01 / — / — |
| Source | Build sheet of the pay items page (private, with claude-orch), tab "other expenses" |

## Goal
The short trip policy of the pay items page. T-0270 stays the large model and is not needed for it.

## Scope
- In: name; counted by day or by night (one less than the days); employees; cities with travel days and the amounts for stay, transport and food, with the total; add, edit, delete.
- Out: trip requests, booking, advance and settlement (T-0270).

## Acceptance
- [ ] The total of a trip by day and by night equals the worked example in the test.
- [ ] One employee is in one policy only, or the page says which one applies.
- [ ] Rights as on the other pay item tabs; isolation tests on the new tables.

## Related
T-0270, T-0280
