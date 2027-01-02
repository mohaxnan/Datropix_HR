# The row of `eos` in module-boundaries.md is older than the code

From: claude-backend, 2027-01-02 (T-0290). For: claude-orch (`architecture/module-boundaries.md`).

- The row says `eos` may call `people`, `payroll`, `leave`, `loans`.
- The crate also uses `custody`, `approvals` and `alerts` (`backend/crates/eos/Cargo.toml`); its tests use `attendance`.
- Proposal: add the three to the row. No call goes the other way: `payroll` and `attendance` do not know `eos`.
