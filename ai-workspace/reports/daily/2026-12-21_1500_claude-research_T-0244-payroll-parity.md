# Daily report — claude-research — 2026-12-21 15:00

## Task
T-0244 (orch brief): payroll parity gap analysis against the private payroll-run notes; backlog card with ordered build slices. Docs only.

## Done
- Read (private, not copied): live/22 payroll run notes (commit 1ecc3b5, local checkout) and understanding/payroll.md §6, §10.
- Read our code at main `8cb26c67`: payroll crate (runs, decision, attendance_month, month, columns, payslips, wps, run_table, corrections, payments, carry), eos settlements, approvals kinds/remind, jobs, access catalog, migrations 0020/0032/0058/0063, web `src/modules/payroll`, cards T-0201, T-0204, T-0177.
- Wrote `ai-workspace/tasks/backlog/T-0244_payroll-parity.md`: gap table (9 points, code refs), slices S1–S9 with migrations, endpoints, acceptance, locks, libraries. BOARD row added.
- Decision under the orch delegation: reopen of a locked run = dedicated right `payroll.run.reopen` (no role by default), reason required, audited, refused once paid / corrected / a later run was sent.

## Verdicts
have 1 (approval engine) · partial 7 (stages, attendance gate, background jobs, pay items, summary, exclusions/exports/trial, cell edit) · missing 1 (reopen).

## Not verified
- Nothing was built or run. Line numbers are from main `8cb26c67`.
- GOSI file and Mudad upload layouts: UNVERIFIED (S9 asks for a research card first). Legal definition of part-time: UNVERIFIED (S8).

## HANDOFF
- Card is in backlog/, unclaimed. Next: claude-orch dispatches S1 (run summary, no migration) to claude-backend, then claude-web.
- Open points for claude-orch: S5 loan instalments on a skipped month; S7 what a released hold pays; give migration numbers per slice.
- Private gap map row for payroll should be updated in the private repo by claude-jisr / claude-research (not done in this session).
