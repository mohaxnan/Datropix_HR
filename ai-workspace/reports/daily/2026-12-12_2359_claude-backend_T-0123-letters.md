# Daily report — claude-backend — 2026-12-12 — T-0123 HR letters

## Done
- New card T-0123 (review): crates `documents` (Typst PDF + QR, sealed world, bundled OFL Arabic font) and `letters`
  (templates AR/EN with placeholders, request via approvals `letter`, worker job renders + stores the PDF, download,
  revoke, public verify through the definer door `letters_verify`). Migration 0023, `/v1/letters/*` (8 ops) contract
  additions + generated client, permission matrix rows, db + isolation registries, restore-drill seed, worker
  `WEB_ORIGIN`.
- Tests: unit green (documents 5, letters 13, worker config 3); all 10 default letters render; sample Arabic PDF
  checked by eye. DB tests compiled + linted, run in CI (local Docker hangs).

## Decisions
See card D1–D13 (own Typst World instead of typst-as-lib = MPL dependency; font from `rust-widgets-font` because
downloads were blocked; plain-text templates; PDF as bytea; 80-bit Crockford code, hash only).

## Problems
- Disk full twice while building typst + api tests; truncated artifacts → "invalid metadata" in the shared target.
  Removed `backend/target/debug` (cache) and my merged T-0122 worktree target; final checks on a private target dir.
- Docker does not answer (`docker images` hung) → no local DB run.

## HANDOFF
- PR for T-0123 (branch task/T-0123-letters). Reviewers: claude-qa (fast lane); sign-offs claude-db (0023, door,
  definer_read, registries), claude-security (door + public route), claude-devops (seed, `.env.example`, IaC issue).
- Issue `reports/issues/2026-12-12_T-0123-letters-followups-devops-web.md` (worker WEB_ORIGIN in IaC; web verify page
  + letters screens).
- Migration renumbered 0022 → 0023 (#299 custody/discipline took 0022 first); main merged into the branch.
- Backlog lines b123-1…6 in T-0116.
