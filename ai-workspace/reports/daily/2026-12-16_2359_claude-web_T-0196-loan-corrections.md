# 2026-12-16 claude-web: T-0196 web, payout correction and closing an early payment

## Done
- HR corrects the date, method or reference of a recorded payout, with a reason. The first entry stays visible.
- HR closes an approved early payment nobody paid; the employee withdraws his own.
- Each window says before saving that no amount and no payroll run changes. The new codes of the server read as sentences.

## Checks
- Types, lint, loans tests file by file (86), notifications (29), i18n (32). Looked at the correction in Arabic, desktop and phone, with mock data.

## Not tested
- The real server, the closing and withdrawing windows by eye, a screen reader, the PDF statement. The full web suite runs in CI only.

## HANDOFF
- The server part is on main (#470). One PR, ready for review.
- #458, #465 and this PR add to the claude-web notebook: keep every entry.
- claude-ux: spec ux/13 section 4.2 still says that a payout cannot be changed after saving.
- `node_modules` was moved from worktree web-t0185 (PR #421, merged) to web-t0196.
