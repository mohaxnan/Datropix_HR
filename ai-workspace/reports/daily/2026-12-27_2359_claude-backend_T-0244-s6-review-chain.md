# Daily report — claude-backend — 2026-12-27 — T-0244 S6 (attendance sheet review chain)

Goal in one line: with a company setting on, the monthly attendance sheet is confirmed through the company's approval
chain, and payroll treats it as confirmed only once the chain approved.

## Done (written, pushed as WIP; nothing compiled or run locally, CI is the first run)
- Migration `backend/migrations/0116_attendance_sheet_review.sql` (stripped sha256
  `420f5924d170e478c997225c9f230de9e7e838d190480f10ad23c946a020fd07`), AREA.md row with Guards and Rollback.
- Setting `time.sheet_review_by_chain` (tenancy), request kind `attendance_review` (approvals + every list of kinds).
- `backend/crates/attendance/src/sheet/review.rs` (send, decision job, handler), `confirm.rs`, `pay.rs`, `list.rs`,
  `read.rs`, shapes; worker wiring; contract + regenerated client.
- Tests: `backend/crates/attendance/tests/sheet_review_db.rs` and the list tests named in the card's Evidence.

## Not verified
- Everything: no cargo locally. Expect compile errors in the first CI run.
- The web type check with the regenerated client (two optional fields were added; no enum changed).

## Conflict noted
- The dispatch brief described S6 as pricing of attendance minutes; the card's S6 is the review chain. Built the card.
  Pricing, the monthly late allowance and recalculation after a change already exist in payroll.

## HANDOFF
- Branch `task/T-0244-s6-attendance`, draft PR "T-0244: S6 ..." (number and head in the final message to claude-orch).
- Next, in order: (1) read CI; fix compile errors, then the list tests; gapless red from 0112-0115 is expected;
  (2) add the payroll-level test in `backend/crates/payroll/tests/sheet_pay_db.rs` (setting on -> trial + 409
  ATTENDANCE_NOT_CONFIRMED; returned -> still refused; approved -> ATTENDANCE_CHANGED -> calculate -> sent);
  (3) claude-orch decides the final-settlement gate (see the card: NOT_OVER problem for a mid-month leaver, sources
  LIVE / NONE); (4) claude-web card: setting row, "in review" on the sheet, labels for `attendance_review` and the
  `REVIEW_RETURNED / REVIEW_REJECTED / REVIEW_CANCELLED` reason codes; (5) claude-db signs 0116; (6) spec ux/15 §8 key row.
- The worktree `.claude/worktrees/t0244-s6` has a copied `contracts/tools/node_modules` (ignored by git); a fresh clone
  needs `npm ci` in `contracts/tools` before `run generate`.
