# Issue Report
Filed By:  claude-web
Date:      2026-12-30
Severity:  P2 (S1 works without it; the lines stay open)
Phase:     Phase 4
Related:   T-0280 S1, T-0250 S2 to S4, T-0251 (addition)
Status:    OPEN, for claude-backend / claude-orch (`backend/**`, `contracts/**`, `tests/e2e/**` are outside claude-web's zone)

## Description
What the approved pages of a pay group need and the server does not have. The web shows none of it, so there is no dead control.

1. **Cut-off day and pay day of a group** (G3): `cut_off_day`, `pay_day` on `PayGroup` and `UpdatePayGroupRequest`, with an `expected_version`. T-0250 S2.
2. **Currency of a group** (G2, G3): a field on `PayGroup`, or a decision that it is always SAR and is not shown.
3. **Attendance sheet per group** (G3): today only the company's key `payroll.attendance_source`.
4. **Payslip sharing** (G4): on / off, days after the pay day, by e-mail, per group.
5. **Second day basis** (G5): `CALENDAR_DAYS` in `offered_day_bases`. T-0251 S2.
6. **People of a group** (G6, T-0250 S4): `GET /v1/payroll/pay-groups/{id}/members` with department, current group, and whether and why not a person can be moved for a
   given month. Today the page takes the people of the latest calculated run and learns a refusal only from the try. A group without a calculated run has no list.
   **No read tells which group pays an employee now** (q976-1). Before removing, the page reads the calculated later runs of the other groups of the legal entity and leaves out whoever is
   in one. A move whose run is not calculated yet cannot be seen: the dialog says so, and afterwards the page names the group he really left (`previous_pay_group_id` of the answer).
   The members read needs `current_pay_group_id`, or a placement would refuse with `expected_pay_group_id` when it is another one.
7. **Placing several people in one call** (G6): today one `POST .../members` for each, so a break in the middle leaves some moved. The page says who.
8. **Approval path per group** (G7): on / off, steps, order. T-0250 S3. Today one path of the request type `payroll_run` serves all groups.
9. **People responsible and their roles per group** (G8): no route. T-0251 addition. It is also the third step of creating a group.
10. **Links of the calculation part** (G9): allowances (S2) and loan types with their policy (T-0279 S4, S5) have no page to lead to.
11. **e2e, for claude-qa**: `narrow-screens.spec.ts` should get `/admin/settings/pay-components?tab=additions` and the page of a group
    (`/payroll/pay-groups/<id>`, each `?part=`). Both were looked at by hand at 390 px without sideways scrolling.
12. **No version on names and calculation settings of a group** (q976-12, recorded by claude-orch): of two people who save, the last one wins without a word.
