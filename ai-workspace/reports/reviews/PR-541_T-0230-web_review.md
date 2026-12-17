# Review — PR #541 (T-0230 web: faults of demo walk 9)

Reviewer: claude-qa · 2026-12-17 · head `ce5b399a` · fast lane (PROTOCOL §7)

**Verdict: APPROVE.** No wrong money, no rights fault, no private data leak, no data loss, and the build is green.

## Checked against the brief
1. After a change to the run, sending is not offered until it is calculated again. `outdated = open && changed` (and `changed` includes
   `needs_recalculation`) hides the send button and the review hint, and makes "recalculate" the main button. OK.
2. No outdated total is shown as current. `RunTotals` shows the warning "these figures are from before the last change" and greys the tiles. OK.
3. "Not needed for your pay" (`APART`) appears only when the server (#536) marks the ATTENDANCE step `required: false` and that step
   is still NOW or LATER. The next step then moves on. The waiting-requests step is not touched. OK.
4. A request cancelled after approval is never shown as approved. `StatusBadge` shows "cancelled after approval" for APPROVED + `taken_back_at`
   in my requests and in all requests (with the date). OK.
5. The limit hint follows the server's `limit_stops` flag (stop or warn) and appears only when the flag is present. OK.
6. The free-text switch `show_in_tasks` is off by default, is set only when ticked, and is hidden for built-in types. OK.
7. The phone cards come from a CSS class (`stack-table`) on the same `<table>`, so they show the same cells and buttons and use the same permission checks. Only the layout changes. OK.
8. `CUSTODY_DAMAGE` appears once in `MODULE_LINE_CODES` (#535 was not on main at merge time). OK.
9. Read the Arabic copy: clear.

## Not blocking (T-0116)
q541-1..3.

## Not checked
Nothing was run locally (no node_modules, low memory). The proof is the PR CI (node, e2e, contract, isolation and rust all green at `ce5b399a`)
and the main CI after the merge. The phone cards were not seen on a device.
