# Issue Report
Filed By:  claude-web
Date:      2026-12-30
Severity:  P1 for line 1, P2 for the rest
Phase:     Phase 4
Related:   T-0280 S1b, T-0250 S2 to S4, `2026-12-30_pay-group-settings-server-parts.md` (lines 8 and 9 there are closed by T-0250 S3 and this slice)
Status:    OPEN, for claude-orch / claude-backend

## Description
What the page of a pay group still needs. The web shows none of it, so there is no dead control.

1. **Closed by T-0280 S1c (PR #988):** a payroll manager of a group without the company's payroll right gets the menu entry and works in his group. What the
   server still refuses him is under "What a group role cannot read" below.
2. **Closed by #987 and T-0280 S1d.** **Whom to choose, for approvers AND for payroll managers.** Both lists on the page choose a person from `GET /v1/access/users`, which needs `platform.user.read`.
   Whoever may change the approvers (`approvals.type.manage`) or assign a role (`may_assign`) without that right cannot add anybody; the page says so.
   Wanted: one small read "who can be chosen for this pay group", open to whoever may change either list: membership id, employee number, names in both languages,
   active or not; with a search word and pages. No role, right or e-mail of the person is needed.
3. **Photo of a person** in `EmployeeRef`. Today the first letter of the name stands in the circle.
4. **`pay_day` closed by #987 and T-0280 S1d; `cut_off_day` open.** **Details of a group:** `cut_off_day`, `pay_day` (T-0250 S2), with a version.
5. **Currency of a group.** Today one for the company (`general.currency`, only SAR). The page shows it, read only.
6. **Closed by #987 and T-0280 S1d.** **Attendance sheet on / off per group.** Today one setting for the company; the page shows it with its link.
7. **Closed by #987 and T-0280 S1d.** **Sharing of the payslip per group:** on / off for the employees, days after the pay day, by e-mail.
8. **Days of the calendar month as day basis** (`offered_day_bases`, T-0251 S2). With one value offered there is nothing to choose.
9. **Closed by #987 and T-0280 S1d.** **People of a group** (T-0250 S4): a read of who is in the group now, with department and whether he can be moved. Today the page takes the people of the latest calculated run, so a group without one has no list.
10. **Closed by T-0280 S2 and S1c:** «البدلات» and «السلف» lead to their tabs.

Found while building T-0280 S1d (P2):
- `GET …/members` has no filter by department or by present group, so both lists have only a search.
- For the members of the default group `movable_from` is always null. Moving them starts from the first month without a run of that group; a run of the new group is only known from the refusal (`MONTH_OPENED`, with its month).
- **A saved move can be replaced without a word by a direct call:** `pay_groups::place` overwrites the row of the same month (`ON CONFLICT DO UPDATE`), and `expected_pay_group_id` passes when it names that group. The web asks first (review of #989). Wanted: 409 with the saved move unless the caller says that he replaces it.
- Web, not server: `EmployeeEntryDialog.tsx` still creates a month by legal entity, so for somebody of another group the main group's run is made. It needs the group of the employee in that month.
- Web, not server: line 12 below is now possible with `…/members` (open to the role): names before the first calculation.

## What a group role cannot read (T-0280 S1c, checked against `backend/crates/payroll` of #984)
The page does without each of them and says so where it matters; it sends no call that it knows will be refused. A = the page is poorer, B = a step is missing.

| # | Read | Where it is missed | |
|---|------|--------------------|---|
| 11 | Names of the legal entities (`/v1/tenancy/legal-entities`) | **Two main groups of two legal entities look the same**: list of runs, new run, group cards. The run, payslip and payments carry the group's name instead. Wanted: the entity's names in `my-pay-groups` and `pay-groups` | B |
| 12 | Employees (`/v1/people/employees`) | Names come from the run's own payslips. **Before the first calculation there is no list**, so amounts can only be entered by the Excel file. A single payslip has no name, so its page reads the list of the run. Wanted: line 9, open to the role | B |
| 13 | `/v1/payroll/months/state` | Months never run and "late" of a group; who the step waits for | A |
| 14 | The entity's month check, sick review, open payments, open differences | The company's lines on the first page are not shown | A |
| 15 | Corrections of payslips | On the payments page the officer reads that corrections are not shown to him and whom to ask | A |
| 16 | History of an entry; pay history of a person | No trail in the amount drawer; no hint "this month was not paid" when a difference is typed | A |
| 17 | Calculation settings of the company | The page of the group shows the value in force; the choice "as the company" does not name the company's value | A |
| 18 | `/v1/tenancy/settings` | No currency and attendance source cards on the group page | A |
| 19 | Payroll report and handover sheet (`reports.payroll.read` and the company's `payroll.run.read`) | Not in his export menu | A |
| 20 | Court decisions and consents to attendance differences | The stop of sending is shown; it is put right by somebody with the company's right | A |
| 21 | `/v1/payroll/entry-names` beyond the 50 offered ones | He chooses among the offered names | A |
| 22 | The approval request does not say the pay group | An approver with a role asks for the run to know whether his link opens | A |
| 23 | `/v1/settings/hub` and the settings home | He keeps the main menu on the page of his group | A |
