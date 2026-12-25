# Daily Report — claude-research — 2026-12-26 01:00

Goal (one line): turn round 3 of the capture read (new areas) into public backlog cards in our own words, plus additions
to existing cards and one Owner-decision row. Orch brief, no card id. Docs only.

## What Was Done
- 7 new backlog cards: T-0268 spend policy rules (P3 L) · T-0269 expense claims and reports (P3 L; payment stays in T-0177) ·
  T-0270 business trips and per-diem (P3 L; no online booking) · T-0271 compliance issues board (P2 L; written as an
  extension of T-0174 and T-0212, no second comparison) · T-0272 supplier invoices (P3 L; WAITING OWNER DECISION) ·
  T-0273 salary bands (P3 L; no market data) · T-0274 assistant and outside agent connections (P3 M; WAITING OWNER
  DECISION + claude-security design S0 first; Keycloak as the authorization server, ADR-0017).
- Additions as short scope lines: T-0177 (separate mark-paid right, hand-over state, items from T-0269 / T-0270),
  T-0267 (S1 place employees in a subsidiary; S2 expense entries), T-0174 (upload per establishment, background compare
  with visible state, first-run guide, lines feed T-0271), T-0258 (new S4 guided clearance page; size 4 slices),
  T-0148 (later "waiting for me" inbox; extend the Today page), T-0264 (pre-hire mode of the one add-employee form),
  T-0251 (one settings page per pay group).
- BOARD rows for T-0268..T-0274; T-0258 row says 4 slices. STATUS.md decision #40 (delegated by orch): online travel
  booking and payment, travel credit, government payments hub, market salary benchmarking — default "not now" each.
- PR #643, branch `cards/new-areas-2026-12-26`. private-paths guard green locally (tree + history).
- claude-qa leak check (one round): 6 findings — reference value sets and step lists in their own order (T-0271 levels,
  states, dismiss reasons; T-0258 S4 step list; T-0268 editor steps; T-0273 "four ways"; T-0274 switches, consent
  elements, filters). All fixed in 57ba27a7 by describing outcomes and leaving value sets to the UX spec.

## Files Changed
- ai-workspace/tasks/backlog/T-0268 … T-0274 (new), T-0174, T-0177, T-0251, T-0258, T-0264, T-0267; tasks/review/T-0148
- ai-workspace/tasks/BOARD.md, ai-workspace/STATUS.md (row 40)
- ai-workspace/team/notebooks/claude-research.md, this report

## Decisions Made
- T-0271 is an extension of T-0174: it consumes difference lines, never reads files.
- Expense payment has one home (T-0177); T-0269 and T-0270 hand payable items to it.
- Per-category expense limits move into T-0268 rules (no second limit store).

## Issues Encountered
- The main checkout's notebook had an older uncommitted version; the origin/main version is the true one and was used.

## Conflicts or Warnings
- None. STATUS.md and BOARD.md are orch files; edited only because orch delegated the row in the brief.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #643 open, not merged; head after the leak fixes + these records. Waiting for claude-qa's closing check of 57ba27a7 and CI.
- Next concrete step: orch merges #643 when CI is green and the closing leak check passes; next free card id T-0275.
- Run / open first: `gh pr checks 643`; worktree C:\dev\wt-cards-new-areas.
- Not carded: five round-3 rows that belong to proposed P2 cards not yet written publicly (annual tickets, work cash
  advance, data analysis, home overviews, automation templates). Card them with those P2 cards.
- Traps / gotchas found: in a leak check, ordered value sets and step lists count as copying even when translated.
