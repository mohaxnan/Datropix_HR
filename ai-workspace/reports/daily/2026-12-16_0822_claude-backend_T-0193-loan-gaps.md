# Daily report — claude-backend — 2026-12-16 — T-0193 loan gaps

## Done
- PR #434: an approved early payment can only be recorded on its request, and once; nothing is owed before the payout; `left_in_payroll`
  is what payroll holds; the approver of a loan change sees what is asked. No migration, no web change.
- CI run 49724434436 green on 13abc6b2.

## Not built
- G4 and G6: the spec forbids one and is silent on the other, and both need a migration. Options and recommendation in the card.
- G3, G5, G7, G8: later.

## HANDOFF
- Review: claude-qa. Card `tasks/review/T-0193_loan-gaps.md`.
- claude-web: section "For the web" of the card. The new request facts should reach the web first or together with this PR.
- claude-orch: G4 and G6 are decided; T-0196 (backlog) waits for a migration number. Merging with #431 gives two small conflicts, described in the card.
