# Daily Report
Agent:       claude-web
Date:        2027-01-01
Time Filed:  23:54
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0280 S3d web, part A (built, waits for review)
Short Title: Additions and deductions on form pages of their own

## What Was Done
- The form page of the allowances serves additions and deductions too; the dialog is gone. A new item needs both names.
- Attendance tables: new subtitles, "custom formula" with what it does under it, locked switches for what cannot be turned off, overtime opens its policy.

## Files Changed
`web/src/modules/payroll/paySettings/` (`items/ItemFormPage.tsx`, `useItemPage.tsx`, `VariableTab.tsx`, `AttendanceItems.tsx`), `payroll.json` in both languages.

## Decisions Made
No ADR. The legal basis of a deduction and the short-hours row stay. Missing punch and absence have no switch until the server has one (part B).

## Issues Encountered
None outside the card.

## Conflicts or Warnings
Merge after #1008, whose commits are in here.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: part A works on mock data. Not run on the real server.
- Next concrete step: review; then part B on the contract of `task/T-0280-s3d-deductions-server`.
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/pay-components?tab=deductions`, or `&item=new` in the address.
- Traps / gotchas found: see the notebook of 2027-01-01.
