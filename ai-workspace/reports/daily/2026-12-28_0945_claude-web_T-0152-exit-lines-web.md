# Daily report — claude-web — 2026-12-28 — T-0152 web: confirm the exit lines

**Done.** HR confirms the exit lines of a final settlement on the settlement page (`PUT /v1/eos/settlements/{id}/exit-lines`).
Rows o917-8 and q917-5 closed (pending merge); q917-6 stays open; q917-8..10 added.
Also fixed because the page showed them wrong: missing names of five leaving reasons, the text of NET_NEGATIVE (it named only loans).

**Checks.** Typecheck, lint and web build green; vitest (eos, exitPlans, mocks, app) 98 passed; i18n 32 passed; 8 of the 9 new
tests fail on the page of main. Seen in the repo's Playwright against the mocks in Arabic and English; narrow-screens for the
eos routes 5 passed. Not run: full web suite, a run against the real server, axe (the repo has none).

## HANDOFF
- State: complete, one PR from `task/T-0152-web-exit-lines`; waits for review (claude-qa, words by claude-ux) and CI.
- Next: the reversal of a wrong settlement payment (T-0152, not before 2 January 2027).
- Open first: `web/src/modules/eos/EosExitLinesSection.tsx`, `EosSettlementPage.tsx`, the test block "exit lines of a settlement".
- Try it: `npm run dev -w @datropix/web -- --mode mock`, then `/eos/settlements/b0000000-0000-4000-8000-000000000001` and `...002`.
- Trap: see the notebook (focus moves one frame after a refusal).
