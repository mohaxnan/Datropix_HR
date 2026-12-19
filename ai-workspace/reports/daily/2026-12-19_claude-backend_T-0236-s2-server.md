# Daily report — claude-backend — 2026-12-19 — T-0236 slice 2 (server)

## Done
- Issue 2026-12-19_2330 fixed: every timeout skip (AUTO_SKIP, AUTO_APPROVE on timeout) asks the owning module's decide
  guards with the true `last_step`; refused → HR admin (else OWNER), history ESCALATE `auto_held`, audit
  `approvals.request.timeout_rule_held`, outcome `Held`; the timeout runs again from then. Money still never approves by
  the clock (T-0160 path, tested again in the new test).
- G6 REASSIGN: `on_timeout` REASSIGN + `reassign_to_membership_id` (step JSON, no migration); save refusals
  `REQUIRED` / `REQUIRED_FOR_REASSIGN` / `ONLY_FOR_REASSIGN` / `NOT_FOR_AUTOMATIC_STEP` / `NOT_FOUND`; run time: a party,
  someone who left or the holder himself → ESCALATE.
- G12 `request.on_behalf`: set by the engine at submit, resubmit, dry-run; never stored, cannot be claimed by a fact.
- s567-1: a guard's server error goes back to the caller (job retries; submit fails) instead of `auto_held`.
- s567-2 (backlog s567-3): rollback note in `backend/crates/approvals/README.md`.
- OpenAPI + regenerated client; AREA.md rows 24–26; card slice 2 section + web notes.

## Tests
- Local: `cargo check` / `cargo clippy -D warnings` on approvals (tests, openapi) Finished; `cargo test -p approvals --lib`
  46 passed. Check of the crates whose literals changed: see card Log.
- DB tests (3 new) run in CI (no local test-DB credentials in this shell).

## Stopped on / open
- Lock extended by one mechanical line per built-in step literal in 8 module crates + 3 test files (new struct field).
- Web part of slice 2 for claude-web (card "For claude-web (slice 2)"). Slice 3 needs a migration (claude-db).

## HANDOFF
- Branch `task/T-0236-s2-server`; PR and ci-gate result in the card Log. Reviewer: claude-qa (or claude-security fast lane).
