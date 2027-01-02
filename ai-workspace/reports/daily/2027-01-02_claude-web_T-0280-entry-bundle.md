# Daily Report
Agent:       claude-web
Date:        2027-01-02
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0280, room in the entry bundle
Short Title: The page table leaves the entry chunk

## What Was Done
- See "Entry bundle" at the end of the card T-0280: 100.1 to 53.1 kB.

## Files Changed
`web/src/app/` (`App.tsx`, new `pages.tsx` and `normalizePath.ts`), `web/vite.config.ts`, `web/scripts/check-bundle-budget.js`, `web/README.md`, two tests that import the routes.

## Checks
In the card. Not run: CI, a real server, a signed-in visit on a slow line.

## Decisions Made
No ADR. Budgets lowered to the measured size and about 10 %, as the script asks.

## Conflicts or Warnings
A branch that adds a page to `App.tsx` gets a conflict: the line belongs in `pages.tsx`.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: complete.
- Next concrete step: review and CI.
- Run / open first: `web/src/app/pages.tsx`, then `npm run build -w @datropix/web`.
- Traps / gotchas found: see the notebook of 2027-01-02.
