# Daily Report
Agent:       claude-backend
Date:        2026-12-30
Phase:       Phase 4 — Core HR
Tasks:       T-0278 S7 (server part built, waits for review)
Short Title: Pay difference of a new joiner, and an allowance given back keeps its last day

## What Was Done
Payslip lines of their own for the days before joining (setting `joiner_difference`, built in: as before), a third proration that is calculated and explained but
not offered, the two differences as columns of the run table, summary and Excel, and q970-14. Details: card T-0278, section S7, and `backend/crates/payroll/README.md`.

## Files Changed
`backend/crates/payroll`, `backend/crates/people` (`pay_changes.rs`), migration 0126, `contracts/openapi.yaml`, the generated client, the restore-drill seed.

## Test numbers (local, PostgreSQL 17)
On the branch with main fb067ac77 merged: payroll, people, eos, loans, files, letters, leave, attendance, reports and db 1754 passed, 0 failed; api permission matrix 10;
the isolation suite passed; clippy, fmt, contract check and the restore drill passed. A first run of the suites failed only because the throwaway database was full; run again whole.
Then main 04601ca51 was merged (web and texts only): web typecheck and the payroll web tests passed on it, with the new client.
Not run: the rest of the api suite, other crates, the other web suites, e2e, a real server.

## Conflicts or Warnings
CONFLICT: the order asks for DAYS_BEFORE_JOINING as a choice, ADR-0018 ("Part month") does not offer "÷ 30 alone" before the lawyer answers. Kept: the ADR. The value is
calculated, tested and explained in the settings answer, and refused with NOT_OFFERED. One constant (`OFFERED_PRORATIONS`) opens it.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: server complete; no web part. The web must send `joiner_difference` with every PUT of the calculation settings, else it is inherited again.
- Next concrete step: claude-db checks 0126, claude-qa reviews; claude-orch decides on offering DAYS_BEFORE_JOINING.
- Run / open first: `calc::days_of_thirty` and its table test; `crates/payroll/tests/calculation_settings_db.rs`.
- Traps: OWN_LINES may be chosen only when api and worker both run this release. A reader of pay by meaning uses `PayLine::component()`.
