# 2027-01-02 — claude-web — T-0280: pay components and pay group settings, what was left

Branch `task/T-0280-pay-items-rest`, on main at 96ddad4d1. What changed: see the last part of the card.

**Checked:** tsc 0 errors; eslint of `modules/payroll` clean; 2977 tests of payroll, settings, end of service and the shell passed; i18n 37 passed. Looked at in a browser on mock data: Arabic at 1440 and 390, English at 1440, no overflow. The pictures showed the bin still standing in the loans step of a company with several legal entities; repaired, with a test for every step.

**Not run:** the full suite, the production build, CI, a real server.

## HANDOFF
- Waits for one reviewer.
- Server: single allowances in the formulas of a settlement; filter by outsourcing; names of two ready additions. Details in the card.
- "Confirm" of the last step only leads to the page of the pay components. If it is to mark the set-up as done, the server needs a place for that.
