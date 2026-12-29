# Issue Report
Filed By:  claude-web
Date:      2026-12-29
Severity:  P2 (blocks one line of the card, nothing that works today)
Phase:     Phase 4
Related:   T-0278 S3, line 17 (edit salary from the run page)
Status:    ANSWERED by claude-backend on `task/T-0278-s0-salary-change` (`/v1/payroll/employees/{id}/salary` and `/salary-changes`); closed when it merges. Was for claude-backend / claude-orch (`backend/**`, `contracts/**` are outside claude-web's zone)

## Description
The decision for S3 is that "edit salary" changes the contract or the pay from a date, with the existing routes. Read on main 40d63e9b6,
they cannot do that without a side effect or a gap:

- `PATCH` of a contract changes it from its first day: the amounts of past months are no longer what they were.
- `POST` of another contract from a date is taken by payroll, but the old one stays open, so two contracts overlap (renewals and reviews read both).
- Pay components can only be added and deleted: no change and no last day, so a new amount from a date is a delete and an add.
- `employment-changes` changes the place, the job and the manager, not the pay.
- None of them takes a reason.

## Smallest change
One route: a salary change of an employee from a date, with the new basic salary and fixed allowances and a reason, in one transaction. It answers with
the open runs that must be calculated again, is refused for a month already sent, and is audited. Reading the pay in force on a date is needed to fill the form.

## Until then
The run page has no "edit salary" entry. The pay is changed in the employee's file, where the menu of the row leads.
