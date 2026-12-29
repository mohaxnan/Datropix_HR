# Issue Report
Filed By:  claude-web
Date:      2026-12-30
Severity:  P2 (the pages are right without it; the files differ from them)
Phase:     Phase 4
Related:   T-0279 S2d (what the run with the real server found)
Status:    OPEN, for claude-backend / claude-orch (`backend/**`, `contracts/**` are outside claude-web's zone)

## Description
1. **One word for deductions.** The payroll pages say «الخصومات», as in the approved design («الاستقطاعات» only as the title of the ring in the run report). The files still say «الحسميات»: payslip PDF (`payslip_pdf.rs`),
   salary Excel (`run_table.rs`), correction PDF (`correction_pdf.rs`), and the reports crate. Unit tests there pin the old word (T-0168).
   The names of the lines («حسم الغياب» and the like) are the same on page and PDF by a test, so they stay until both change together. The upload
   template takes the kind «حسم»; the page quotes it as the template writes it.
2. **Paid in cash.** `payment_method` has no value for cash, so `by_payment_method` and the summary PDF count these people as NO_BANK_ACCOUNT. The page
   tells them apart by `salary_destination` and `by_salary_destination`; the PDF does not.
3. **Who changed a loan.** `LoanTimelineEntry.actor` is an employee, and is left out for a user without an employee record. The history says "a user
   without an employee record"; a field with the name of the user account is missing (for example `actor_user_name`).
4. **PDF count.** The summary PDF says 47 people where the page says 46 (row F11 of the real run). Not looked into here.
