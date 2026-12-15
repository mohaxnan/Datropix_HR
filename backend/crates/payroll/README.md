# payroll (layer 3, module `payroll`) — card T-0121

Monthly payroll per legal entity: pay components, GOSI rates as data, runs, payslips, the comparison with the
previous month and the WPS bank file. Migration `0020_payroll.sql`; API `/v1/payroll/*` (bins/api `routes/payroll.rs`);
worker job `payroll.run.decided`; demo bin `demo-seed-payroll`.

## Flow
`DRAFT` → calculate → `CALCULATED` (re-calculate freely; entries editable) → review → `REVIEWED` (approvals request
`payroll_run`, default chain: OWNER, never the requester) → decision job → `APPROVED` (or back to `CALCULATED` when
rejected / cancelled) → lock (manual, `payroll.run.lock`) → `LOCKED`. The database enforces the state machine and
freezes payslips / entries / totals once reviewed (triggers in 0020).

## Rules (src/calc.rs — pure, unit-tested)
- money: integer halalas; one exact fraction per line in `i128`, rounded half away from zero;
- fixed components = contract basic + housing + other + recurring components valid on the last paid day; pro rata
  `employed days / calendar days` for a part month;
- daily wage = monthly wage / 30 → absence days (attendance) and unpaid leave days (leave) deducted at it;
- sick days below full pay (Art. 117, `leave::payroll::sick_reduced_days`): line `SICK_LEAVE_REDUCED` per tier =
  daily wage × days × unpaid share (`rate_bp` 2500 or 10000), official holidays excepted; not earned for Art. 93;
- early leave, short hours and missing punches are NOT deducted: counts in `facts` + warning `ATTENDANCE_NOT_PRICED`;
- minute wage = monthly wage / (30 × contract weekly hours × 60 / company work days); late minutes above the monthly
  allowance deducted at it when `payroll.late_deduction = MINUTE_RATE` (default `NONE`);
- overtime (Art. 107): hourly wage + 50 % of the hourly basic wage, per entered minute;
- GOSI: contribution wage basic + housing within the regime's bounds, pro rata; regime derived from nationality and
  hire date (`SAUDI_LEGACY` / `SAUDI_NEW` from 2024-07-03 / `NON_SAUDI`). Seeded rates are the commonly published
  figures and are flagged `needs_verification` — verify against GOSI before production.

## Boundaries
People data only through `people::payroll` (contracts, bank details) and `people::directory`; attendance through
`attendance::report::compute`; unpaid leave through `leave::payroll::unpaid_days`, sick tiers
through `leave::payroll::sick_reduced_days`; legal-entity header through
`tenancy::legal_entities::payroll_header`. The WPS file is returned, never sent; it carries IBANs and identity
numbers and is never logged (the audit row holds counts only).
