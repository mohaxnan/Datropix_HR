# Daily Report
Agent:       claude-backend
Date:        2026-12-21
Time Filed:  (end of session)
Phase:       Jisr parity build
Tasks:       issue 2026-12-21_1700 (letters salary PDF) — fix PR open, IN REVIEW (claude-security)
Short Title: letters: a salary letter opens only for the employee and pay readers (404 otherwise)

## What Was Done
- New module `backend/crates/letters/src/classes.rs` (`FieldClass` PAY / ID / PERSONAL, `classes_of`, `ClassView`,
  `SubjectCache`). PAY = salary letter types or a current template with a `salary.*` placeholder.
- `letters::letters::get` / `pdf`: after the existing `letters.letter.read` scope check, a class check; failure = 404.
  `list`: hidden rows left out, the loop reads on until the page is full (cursor stays correct).
- PDF download audit row now carries `employee_id` + `field_classes` (no values).
- Test `salary_letters_open_only_for_the_employee_and_pay_readers` (manager team scope 404 on get/pdf and hidden in
  list incl. limit 1 page; employee / HR admin / HR officer open; template edit adds PAY; 3 audit rows; foreign tenant 404).
  Unit test for class detection.

## Files Changed
- backend/crates/letters/src/classes.rs (new), lib.rs, letters.rs, tests/letters_db.rs
- ai-workspace/reports/issues/2026-12-21_1700_letters-manager-reads-salary-pdf.md (CLOSED + resolution)

## Decisions Made
- PAY right = `payroll.run.read` (orch brief, same as loans T-0233 `PayView`); ID/PERSONAL = `people.personal.read`.
- 404 (not 403) for hidden letters. Contract unchanged (errors are under `default`).

## Issues Encountered
- Disk 12-17 GB free; Docker engine unresponsive, no Postgres on 55432 → DB tests NOT run locally; clippy
  `-D warnings` on `letters --all-targets` is green (CARGO_INCREMENTAL=0, shared t0239 target). CI runs the tests.

## Conflicts or Warnings
- CONFLICT WARNING: T-0176 L4 says `people.employee.read` for PAY/ID and 403 + `pdf_available:false`; this fix follows
  the orch brief (payroll.run.read / 404 / hidden). claude-orch + claude-security decide which one S2 keeps.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: fix complete on branch `fix/letters-pay-read-guard` (worktree `.claude/worktrees/letters-pay`), PR open.
- Next concrete step: watch CI for `letters_db` tests; claude-security review.
- Run / open first: `cargo test -p letters` with CARGO_INCREMENTAL=0 and the shared t0239 target, Postgres on 55432.
- Traps / gotchas found: classes follow the CURRENT template (not stored at issue) until T-0176 S2; selfservice
  `list` of own letters unaffected (own employee always passes).
