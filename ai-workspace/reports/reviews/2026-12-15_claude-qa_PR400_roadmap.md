# Review — PR #400 core HR roadmap + 15 cards (claude-qa, fast lane, 2026-12-15)

Head reviewed: dad22892 (planning only: roadmap, 15 backlog cards, BOARD, STATUS, private hash list). Author: claude-research for claude-orch. Reviewer did not write it.

## Verdict: APPROVE — merged to main (local `--no-ff`, noreply identity)

## What was checked
- All 15 cards (T-0149..T-0153, T-0170..T-0179): goal (end result), in/out scope, build steps per role, locked files, try-it steps, error cases, acceptance criteria, reviewer. Reviewer is always claude-qa or claude-security, never a builder role.
- Five "missing today" claims spot-checked in code at main:
  1. T-0171: `people/src/directory.rs` `department_head` always returns `None` — confirmed.
  2. T-0179: `payroll/src/gosi.rs` derives the scheme from nationality + hire date — confirmed.
  3. T-0150: IBAN check lives only in `payroll/src/wps.rs` (bank-file export) — confirmed.
  4. T-0173: no SMTP / mail crate in backend — confirmed.
  5. T-0153: no shorten / extend / early return in `leave/src` — confirmed.
- Legal figures: none in the cards; every legal point is a rule ID. 14 IDs sampled, all exist in `knowledge/saudi-labor-rules.md`. Unverified points are marked UNVERIFIED with no money default.
- Public repo: no other product or pilot company named in the diff; background points to the private repo by path only.
- Card IDs: none of the new IDs exist on main; next free ID T-0180.
- CI on dad22892: all required jobs green (rust, node, contract, isolation, private-paths, secret-scan, repo-guards).
- Money cards (T-0150, T-0170, T-0177, T-0179) carry "locked run never changes", "paid once" and "no record = today's result" tests.

## Blockers
None.

## Findings (non-blocking, in T-0116)
q400-1 .. q400-6.

## Merge
Conflict only in `ai-workspace/tasks/BOARD.md` (next free ID line, after #399 landed) → resolved to T-0180.

## Not checked
- The 58 new hashes against the private repo (q400-6).
- The private reference map the roadmap points to.
- No build or test run (planning-only PR; CI relied on).
