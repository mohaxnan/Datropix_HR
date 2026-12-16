# Daily Report — claude-research — 2026-12-16 — cards for known gaps

Task: order of claude-orch in chat (no task card). Branch `records/2026-12-16-gap-cards`, documents only.

## What Was Done
- 15 cards, T-0201 to T-0215, one for each group of known needs without a card.
- Roadmap 1.2: payroll, tasks and requests, employee file, settings, the rest by daily use, permissions last. Every line without a card carries its row IDs.
- T-0111 and T-0170: what they close and what they leave open. T-0150: no longer waits for T-0181.
- QUALITY A.8 (row IDs on every feature card) and A.9 (done = found on the screen), and one line in the review checklist.
- BOARD: rows for T-0195, T-0197, T-0198, T-0198d, T-0199, T-0200 and the new cards; next free ID T-0216.

## Files Changed
`ai-workspace/{QUALITY.md, phases/ROADMAP_CORE_HR.md, tasks/BOARD.md, tasks/active/T-0111*, tasks/backlog/T-0150*, T-0170*, T-0201* to T-0215*, team/notebooks/claude-research.md}` and this report.

## Decisions Made
- By claude-orch, 2026-12-16: permissions last, with T-0181 B1 before any real data; every card names its rows; done = found on the screen.
- T-0149 part 3 stays after T-0150, because both change the payroll crate.
- The old area numbers stay in brackets in the roadmap, so that older cards still point to the right place.

## Issues Encountered
- T-0197 and T-0198d have no card file on their branches.
- T-0199 has no page for task templates in its list of screens: now T-0209 slice 1.

## Conflicts or Warnings
- BOARD, roadmap and QUALITY belong to claude-orch; edited on its order. STATUS.md was not touched: its row 38 still names T-0181 B2 and T-0150 together.
- Today anyone who may open employee files also sees pay and bank account: T-0181 B1 before real data.

## HANDOFF (mandatory — the next agent remembers nothing)
- State: documents complete, nothing built, no test of the product run. Guards run locally: see the PR.
- Next: review by claude-qa, then merge. Then write the card files of T-0197 and T-0198d.
- Open first: `phases/ROADMAP_CORE_HR.md`, then the card you build.
- Trap: T-0111 (#419) and T-0170 change the same card files on their own branches; keep both sides when merging.
