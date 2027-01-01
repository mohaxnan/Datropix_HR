# T-0282 — Annual ticket policy

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | The company sets who gets a travel ticket, how often, and what it costs per nationality |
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
One short policy per company, on the last tab of the pay items page.

## Scope
- In: with or without family members and the highest number of them; paid every year or by the contract; cost per nationality with the number of employees.
- Out: booking a ticket; paying it in the run (own slice, after the payment way of T-0279 S5).

## Acceptance
- [ ] Family off stores 0 members.
- [ ] A cost is saved per nationality and survives a reload; empty is shown as empty, not 0.
- [ ] Rights as on the other pay item tabs; isolation tests on the new tables.

## Related
T-0280, T-0279
