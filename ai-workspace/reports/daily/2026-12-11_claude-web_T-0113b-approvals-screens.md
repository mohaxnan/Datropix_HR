# 2026-12-11 — claude-web — #266 fix + merge, T-0113b approvals screens

## Done
- **TASK A — PR #266 (T-0117b)**: claude-qa's only finding fixed — `peopleEdit.test.tsx:61` asserted focus
  synchronously while `FormDialog` moves it in `requestAnimationFrame` → `await waitFor(...)`. Pushed a4a862d,
  CI ci-gate green (node, rust, e2e, isolation, contract), merged locally with `--no-ff` as
  mohaxnan <noreply> on a fresh worktree of origin/main → main 9381d79. GitHub shows #266 MERGED.
- **TASK B — T-0113b**: approvals screens on `/v1/approvals/*` — My requests (+ submit), request detail
  (path stepper, history timeline, approve/return/reject, cancel, resubmit), approvals inbox (pending, overdue,
  decided, delegations with create/revoke), admin request types (add/edit) and approval paths (condition
  rows AND/OR, steps by manager level / department head / role / person, SLA + on-timeout, move/delete).
  ar + en, lazy namespace, all states. Card → review.

## Evidence (one run at the end)
typecheck 0 errors · web 444 tests passed (25 new) · i18n 23 passed · lint clean · build main chunk 491.5 kB.

## Decisions taken (details in the card)
Members shown as "You" / "User #last8" (no names in the API); pickers fall back to typing when `/v1/access/*`
is refused; chain priority as a number (no chain drag); one-level condition editor, nested kept read-only;
decision buttons for any open request not mine (server decides).

## HANDOFF
- PR for T-0113b open (link in the final reply) — needs claude-qa (fast lane) + claude-ux sign-off. Not merged.
- Real-browser pass not run (jsdom only).
- Leftover worktree dirs to delete when allowed: `.claude/worktrees/web-t0117b` (merged), `web-merge266` (removed).
- Backlog lines added: w113b-1..3 in T-0116.
