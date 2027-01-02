# reports — layer 4 (card T-0129)

The standard HR reports for the people in the caller's scope, each as JSON and as an Excel workbook.

| Report | Permission(s) | Data from |
|--------|---------------|-----------|
| headcount (department, position, nationality group, gender, monthly hires / leavers, Saudi share) | `reports.headcount.read` | `people::reporting` |
| attendance summary (late, absent, hours) | `reports.attendance.read` | `attendance::report::compute` |
| leave balances + days taken | `reports.leave.read` | `leave::reporting` |
| payroll summary of a run (components by name, GOSI, departments) | `reports.payroll.read` + `payroll.run.read` | `payroll::reporting` (stored payslips) |
| expiring documents + contract / probation ends | `reports.documents.read` | `people::insights` |
| end-of-service liability on a date | `reports.eos.read` + `eos.settlement.read` | `eos::reporting` (the settlement calculation) |
| outstanding loans | `reports.loans.read` + `loans.loan.read` | `loans::reporting` |
| discipline summary | `reports.discipline.read` + `discipline.violation.read` | `discipline::reporting` |

The salary handover sheet (`handover.rs` + `handover.typ`, T-0168) is a paper, not a report: PDF or Excel, never
JSON. Same permissions and people as the payroll summary; amounts come from the stored payslips.
- LOCKED run = signature and date columns; APPROVED = a review copy without them; anything else is 409.
- It never says a salary was paid. `PER_EMPLOYEE` prints one page each, only for people with a positive net.
- Limits: 1,000 rows, or 300 pages per employee. Above 300 rows / 100 pages the PDF has no accessibility tags
  (they would pass the 2 MB limit). After a layout or limit change run by hand:
  `cargo test -p reports --release the_longest_files -- --ignored`.

The files of the monthly attendance sheet (`month_sheet.rs` + `month_sheet.typ`, T-0149): PDF (A4 landscape, Arabic)
and Excel. Permission, reach, filters and audit event are the sheet's (`time.sheet.manage`, `time.sheet.export`, in
`attendance::sheet`); this crate only lays the numbers out. An open sheet says «مسودة غير مؤكدة» on every page. Limit
1,000 people; the same note about tags.

The employee list as a file (`employee_list.rs`, T-0210): the right, the filters and the query of the list (`people::employees::matching`),
with the columns the reader chose from a closed set. Limit 10,000 people, then refused.

The list of the company's requests (`all_requests.rs`, T-0206): Excel only, the rows of `approvals::overview` with its
permission (`approvals.request.read`), reach, filters and audit event (`approvals.request.export`). Limit 5,000 requests.

The employees and their social insurance (`insurance_people.rs`, T-0291): Excel only, the rows, rights, filters, limit (20,000) and audit
event of `payroll::insurance_people`. The one file here with an identity number beside the summary of one person: masked, and only for
who may see it on the list.

One request on paper (`request_print.rs`, `request_words.rs`, `request_print.typ`, T-0206): PDF, Arabic or English, exactly what
`approvals::requests::get` answers the same reader; audited as `approvals.request.print`. A new fact of a built-in type needs its
words in `request_words.rs` (a unit test fails otherwise); a code without words is counted on the paper, never printed.

The printed summary of one person's file (`person_summary.rs` + `person_summary.typ`, T-0210): chosen parts, each read through its own
service; one part without its right refuses the paper. Audited on the employee.

Rules that must stay true:
- The employees shown are those covered by ALL the permissions a report checks (intersection of scopes).
- No identity number, IBAN, birth date or mobile is read by any report (the summary of one person and the insurance list, above, are no reports).
- `xlsx.rs` is the only place that writes a workbook: right-to-left sheets, Arabic headers, real number / date
  cells, text ALWAYS as a string cell (never a formula); money stays integer halalas until the cell.
- The information sheet names the legal entity and the department, never an id. Unknown, another company's or out of
  the reader's reach: the same empty cell (T-0191).
- A file never looks more final than the screen (T-0195): a warning on a report's screen also stands above the figures of every
  sheet (`Figures::notes`) and on the information sheet. New warning on a screen = new note here. No raw codes; the words of
  `packages/i18n/locales/ar/reports.json`.
- The information sheet names the dates really used (`ReportFilter::used`); the audit event keeps the filter as chosen.
- Every export writes one audit event `reports.report.export` (report, filters as ids/dates, row count).
- Nothing else is written; reports never query another module's tables directly — new data goes through a
  `reporting` function of the owning crate.

Tests: unit tests in each file; `tests/reports_db.rs` (PostgreSQL: scope, isolation, audit, no identity numbers).
