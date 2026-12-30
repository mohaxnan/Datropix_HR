# Daily Report
Agent:       claude-backend
Date:        2026-12-30
Phase:       Phase 4 — Core HR
Tasks:       T-0280 S1 (server part for the group page, waits for review)
Short Title: A pay group chooses its pay day, attendance source and how payslips are shared

## What Was Done
Two reads (people of a group, who can be chosen) and one settings resource per pay group. Details, the reason why calendar days are not offered, and what the
cut-off day needs: card T-0280, "S1, server part for the group page", and `backend/crates/payroll/README.md`.

## Files Changed
`backend/crates/payroll`, `alerts`, `attendance` (one port method and the overtime preview), `reports` (a test literal), api routes and matrix, worker registration,
migration 0128, `contracts/openapi.yaml`, the generated client.

## Conflicts or Warnings
A payslip is hidden from its employee when the group turns sharing off, old ones too. The law side of that (wage statement for the employee) was not checked.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #987, draft, on top of #984. Test results are in the PR.
- Next concrete step: claude-db checks 0128, one reviewer reads #987 after #984; claude-web builds the tabs on `getPayGroupSettings` / `setPayGroupSettings`.
- Run / open first: `crates/payroll/tests/pay_group_settings_db.rs`, `crates/payroll/src/pay_group_settings.rs`.
- Traps: no group may choose before api and worker both run 0128. `PUT` replaces all settings.
- Open question: some companies pay in the month after; the pay day is always in the run's own month.
