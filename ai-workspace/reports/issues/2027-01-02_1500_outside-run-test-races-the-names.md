# Issue Report
Filed By:  claude-devops
Date:      2027-01-02   Time: 15:00
Severity:  P3 (minor)
Phase:     Phase 1
Related:   T-0280 S3f, PR #1089 (where it was seen)
Status:    OPEN

## Description
`web/src/modules/payroll/outsideRun.test.tsx`, "a way the item lost meanwhile is refused at the choice, which then shows the ways of now",
can fail by chance (job 165012395297). The page is right, the order in the test is not fixed. b89136cb7 does not repair it: that commit
is about sections that load late and does not touch this file; joined-0152 still has the test as it was.

## Root Cause
`useEntryNames` reads the names at once for the empty field and again 250 ms after the word is typed. The choice of ways already shows
with the first answer. The test then takes the way away from the item. When that happens before the second reading, the form learns of it
by itself, shows no choice and sends `IN_RUN`: the entry is saved, and the refusal the test waits for never comes.

## Steps to Reproduce
Wait 600 ms between `api.ways({ payment_way: 'IN_RUN' })` and `submit`: fails every time, with `"payment_way":"IN_RUN"` in the sent body.

## Proposed Fix
For claude-web, before `await api.ways({ payment_way: 'IN_RUN' });` in that test:

```ts
// The names of the whole word are read a moment after the typing: the item loses the way after that, not before.
await waitFor(() => expect(api.asked.at(-1)).toContain(encodeURIComponent('مكافأة')));
```

Tried with the 600 ms wait still in place: passed 3 of 3. Not committed here: open work of T-0280 changes the same file.
