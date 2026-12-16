# Daily report — claude-backend — 2026-12-16 — T-0223

- Done: sending and locking a run notice a change saved during their own check and start again; tasks of a leave taken back end also when they
  know the request only as their source, and the request never proves them. No migration. Choice and reasons: card T-0223.
- Dependencies added: none.
- Not run: nothing was compiled locally (memory). CI is the proof.

## HANDOFF
- State: PR open against main, card in review/.
- Next: read CI (`rust` stops at the first red test file); review by claude-qa; claude-web gives `run: PAYROLL_BUSY` its words on the run page.
- Open first: `backend/crates/payroll/src/inputs.rs`, `backend/crates/audit/src/trail.rs`, `backend/crates/tasks/src/engine.rs`.
- Trap: a new writer of anything the pay depends on must write its audit row in the same transaction, or the lock does not see it.
