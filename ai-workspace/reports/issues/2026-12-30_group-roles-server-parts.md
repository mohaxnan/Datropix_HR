# Issue Report
Filed By:  claude-web
Date:      2026-12-30
Severity:  P1 for line 1, P2 for the rest
Phase:     Phase 4
Related:   T-0280 S1b, T-0250 S2 to S4, `2026-12-30_pay-group-settings-server-parts.md` (lines 8 and 9 there are closed by T-0250 S3 and this slice)
Status:    OPEN, for claude-orch / claude-backend

## Description
What the page of a pay group still needs. The web shows none of it, so there is no dead control.

1. **A payroll manager without the company's payroll right does not reach his group in the web yet.** The server lets him in
   (`GET /v1/payroll/my-pay-groups`, T-0250 S3). The web opens the payroll pages and their menu entry only for `payroll.run.read` (`app/routePermissions.ts`), and the
   buttons of a run ask the company rights. A web slice of its own: menu, routes and the buttons of the run by the rights in the group. No server change is known to be needed. **Until then a role
   given on this page works only for somebody who already reads payroll.**
2. **Whom to choose.** The person list is `GET /v1/access/users` and needs `platform.user.read`. Whoever may change the approvers (`approvals.type.manage`) but not read users
   cannot add anybody; the page says so. Wanted: a small read "who can be chosen for this group" (name, number, access) for whoever may change the approvers or the managers.
3. **Photo of a person** in `EmployeeRef`. Today the first letter of the name stands in the circle.
4. **Details of a group:** `cut_off_day`, `pay_day` (T-0250 S2), with a version.
5. **Currency of a group.** Today one for the company (`general.currency`, only SAR). The page shows it, read only.
6. **Attendance sheet on / off per group.** Today one setting for the company; the page shows it with its link.
7. **Sharing of the payslip per group:** on / off for the employees, days after the pay day, by e-mail.
8. **Days of the calendar month as day basis** (`offered_day_bases`, T-0251 S2). With one value offered there is nothing to choose.
9. **People of a group** (T-0250 S4): a read of who is in the group now, with department and whether he can be moved. Today the page takes the people of the latest calculated run, so a group without one has no list.
10. **Allowances and loans in the calculation part:** two of the six links have no page to lead to (T-0280 S2, T-0279 S4 and S5). The web adds them with those pages (`calcLinks`).
