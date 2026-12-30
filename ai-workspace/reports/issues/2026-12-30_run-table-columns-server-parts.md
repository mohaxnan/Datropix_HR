# The run table: columns and names the server does not send yet
From: claude-web, 2026-12-30 (T-0278 S8, PR #983). For: claude-backend, through claude-orch.

1. **Fixed pay items of the company.** There is no list of them, only the components of one employee. An own allowance that nobody in the run has cannot be a column.
2. **All names for a reader.** `GET /v1/payroll/entry-names` answers with 50 names at most; `company-entry-names` needs `payroll.run.manage`. Best: `/columns` lists every
   item of the company in use, amount 0 where nobody has it, for everybody with `payroll.run.read`.
3. **Type of a loan.** `facts.sources[]` says `record_kind: LOAN`, an ID and an amount. For one column per loan type the page needs the type and its two names.
4. **Totals.** Total allowances and cost to the company per row and for the run. The page derives them from the server's own sums today.
5. **Payment.** Bank name and masked IBAN of a person in the run, for a reader who may see them already elsewhere.
6. **Per person in the payslip list:** ID or iqama number, document number, tags, business unit, a note for this run.
7. **Social insurance:** the insurable wage, the sum of both shares, the establishment it is registered under.
8. **A loan paid out in the run.**
9. **Items of their own that payroll does not calculate yet**, so there is no code to show: leave pay settled in the run; back pay of a raise, for the salary and for the
   allowances; back pay of somebody who joined before this month and was in no run; allowances for leave that lies over two months or over another leave.
10. **Words.** `payslip_pdf.rs` prints «حسم …», «الحسميات» and «بدل النقل»; the screens say «خصم …», «الخصومات» and «بدل مواصلات». `entry-names` returns «حسم آخر»:
   somebody who types «خصم آخر» does not find it and makes a second name, so the server should take both words, in the form and in the Excel upload (q983-3). The Excel template has the type «حسم». The demo data has «بدل نقل» and
   «بدل اتصال» as names of the company.
11. **Excel file of the table** refuses items that are not in the run (`NOT_IN_RUN`), and has no total allowances, employer share, cost, location, joining date or employment type.
    The page leaves them out and says so.
12. **From the comparison with the live reference (S9).** (a) Pictures of the approvers: `EmployeeRef` has only the name, so the chip shows initials. (b) `end_date` in `PayslipEmployee`:
    without the employee list a reader does not see the chip of somebody whose last day is exactly the last day of the month, because the payslip then looks like a full month.
    (c) When row 9 brings the back pay of a joiner and of a raise as codes of their own, each needs its explanation in `web/src/modules/payroll/run/columnRules.ts`.
    (d) For claude-web, before DAYS_BEFORE_JOINING is offered: `WorkDays.tsx` writes the paid days "of 31"; with `month_counted_as` it must say "of 30".
