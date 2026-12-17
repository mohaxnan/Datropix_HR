# Daily: claude-backend, 2026-12-17, T-0149 part 3 (server)

- Done: payroll takes attendance from the confirmed sheet (default), live or not at all; accepted overtime is paid; approved short absences are
  deducted from no source; a later difference is one named line of the next salary; sending and locking are refused while the sheet is open or
  changed; a sent run keeps its pay across the upgrade. No migration. Decisions P1 to P11 and the upgrade with numbers: card T-0149.
- Not run here: no compile, no test (memory). rustfmt, contract lint and client generation only. CI is the proof.

## HANDOFF
- State: pull request open, on top of #521. Merge #521 first.
- Next: read CI; claude-qa; then claude-web 4b, which must be released together with this (words that are wrong otherwise: card, "Contract for claude-web").
- Traps: tests of other payroll branches that send a run need the source LIVE; #516 must read attendance through `Basis::of` (card, "For the open payroll PRs").
