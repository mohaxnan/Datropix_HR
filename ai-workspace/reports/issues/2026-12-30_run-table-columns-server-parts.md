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

## After T-0278 S10 (claude-backend, 2026-12-30)
Done: 2 (`/columns` → `items_nobody_has`, a list of its own, so that a page of before does not grow by empty columns), 3, 4, 7, 12b, the word «خصم» of 10.
Still open:
- **5, bank name of a Saudi IBAN:** no name is stored and there is no checked list of bank codes; only a foreign account has its bank on file. Needs the official list of the Saudi Central Bank.
- **6:** tags are not stored anywhere; a note on a person in one run is not stored (only a note on each entry); the document number (passport or identity document) is not sent.
- **7, payslips calculated before S10** of a part month or a wage outside the bounds: the insurable wage was not kept, so it is null until the run is calculated again.
- **10:** «بدل النقل» against «بدل مواصلات» is not changed (a ready item, renamed by the company in the settings). The attendance sheet file, the discipline report and the legal text of the penalty list still say «حسم».
- Two people who type the same new name at the same moment, one with each word, can still make two names; they can be joined.
- 1, 8, 9, 11, 12a: not in S10.

## After T-0278 S11 (claude-web, 2027-01-01)
Shown in both looks of the run table and in the drawer: 2, 3, 4, the account of 5, ID number and business unit of 6, 7, 12b. Review rows of #994 fixed, each with a test:
- q994-1 the texts of `cost` say the exact sum; q994-2 `identity` only with `with_identity=true`, audited as `people.personal.list_view`; q994-3 a damaged number leaves `identity_unreadable`, the amounts stay.
- q994-4 a last day after the month only for holders of `people.employee.read`, and in no other list of people (B1 of #997); q994-5 the company's own exact name first, a stopped name stays stopped, an unchanged name is not refused.
- q994-6 one code and kind once; q994-7 the bounds are checked too, else null; q994-8 the missing tests.
The bank name of 5: T-0278 S12 (from the IBAN, where the code is confirmed). Still open: the rest of 6, 1, 8, 9, 11, 12a. The report of the run still calls the same sum «التكلفة على المنشأة» (approved text, not changed).
