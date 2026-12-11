# Daily report — claude-backend — 2026-12-12 — T-0121 Payroll v1

## Done
- New card T-0121 (created on the Owner/orch instruction "PAYROLL v1"), claimed, built end to end, → REVIEW (one PR).
- Migration `0020_payroll.sql`: tenant tables `payroll_pay_components`, `payroll_gosi_rates` (data, append-only,
  `needs_verification`), `payroll_runs` (one per legal entity + month; state-machine trigger, totals frozen once
  reviewed, LOCKED never changes), `payroll_run_entries` + `payroll_payslips` (change only while the run is open —
  trigger); permission catalog `payroll.*`.
- Crate `payroll` (layer 3): pure `calc` (proration, daily wage /30, absence, unpaid leave, late rule, overtime
  Art. 107, one-offs, GOSI per regime, one rounding per line), `gosi` (seeded effective-dated rates, regime derived),
  `components`, `runs` (create / entries / calculate / review = approvals submit in one tx / lock), `payslips`
  (+ comparison with the previous month), `wps` (SIF EDR/SCR file with the `csv` writer, export only, audited by
  counts), `decision` (worker job `payroll.run.decided`), `demo`.
- Read helpers in other crates (my zone): `people::payroll` (employees + contract of a period, decrypted bank details
  for the bank file only), `leave::payroll::unpaid_days`, `tenancy::legal_entities::payroll_header`, two company
  settings in group PAYROLL (`payroll.late_deduction`, `payroll.late_allowance_minutes`).
- API `/v1/payroll/*` (14 paths, 18 operations) contract-first block generated from the server dump + generated client;
  permission matrix rows; isolation + db registries (5 tables, 10 FK probes, `FkTarget::PayrollRun`); restore-drill
  seed rows; demo: role permissions in seed.sql, bin `demo-seed-payroll`, demo-up step.

## Tests
fmt clean · clippy 0 · workspace 86 binaries green (payroll 25 unit + 2 DB, matrix +18 cases) · isolation 38 · contract check OK.

## Problems
- Disk at 99–100 % (2.5–6 GB free): shared `C:/dev/Datropix_HR/backend/target`, `debug = 0`.

## HANDOFF
- PR for T-0121 open (not merged). Reviewer: claude-qa (fast lane); sign-offs: claude-db (0020 + registries),
  claude-devops (demo seed.sql / demo-up / drill seed). claude-web can build the payroll screens on the contract.
- Follow-ups in T-0116: b121-1 … b121-6 (GOSI regime override + GCC, verify seeded rates, sick tiers, bank-specific WPS
  columns, employee self-service payslips, day-weighted mid-month changes).
- Migration 0020 = next free on main at push time; renumber if another 0020 lands first.
