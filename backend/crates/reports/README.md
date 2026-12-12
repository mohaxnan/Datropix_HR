# reports — layer 4 (card T-0129)

The standard HR reports for the people in the caller's scope, each as JSON and as an Excel workbook.

| Report | Permission(s) | Data from |
|--------|---------------|-----------|
| headcount (department, position, nationality group, gender, monthly hires / leavers, Saudi share) | `reports.headcount.read` | `people::reporting` |
| attendance summary (late, absent, hours) | `reports.attendance.read` | `attendance::report::compute` |
| leave balances + days taken | `reports.leave.read` | `leave::reporting` |
| payroll summary of a run (components, GOSI, departments) | `reports.payroll.read` + `payroll.run.read` | `payroll::reporting` (stored payslips) |
| expiring documents + contract / probation ends | `reports.documents.read` | `people::insights` |
| end-of-service liability on a date | `reports.eos.read` + `eos.settlement.read` | `eos::reporting` (the settlement calculation) |
| outstanding loans | `reports.loans.read` + `loans.loan.read` | `loans::reporting` |
| discipline summary | `reports.discipline.read` + `discipline.violation.read` | `discipline::reporting` |

Rules that must stay true:
- The employees shown are those covered by ALL the permissions a report checks (intersection of scopes).
- No identity number, IBAN, birth date or mobile is read by any report.
- `xlsx.rs` is the only place that writes a workbook: right-to-left sheets, Arabic headers, real number / date
  cells, text ALWAYS as a string cell (never a formula); money stays integer halalas until the cell.
- Every export writes one audit event `reports.report.export` (report, filters as ids/dates, row count).
- Nothing else is written; reports never query another module's tables directly — new data goes through a
  `reporting` function of the owning crate.

Tests: unit tests in each file; `tests/reports_db.rs` (PostgreSQL: scope, isolation, audit, no identity numbers).
