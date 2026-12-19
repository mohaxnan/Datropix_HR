# Review — PR #553 T-0233 (loan consent question by the reader's own rights)

Reviewer: claude-security (independent; did not write it). FAST LANE, one round. Head f4888f82, ci-gate green.
Verdict: **APPROVE**, merged locally `--no-ff` into main (noreply identity).

## What was checked (static reading; nothing compiled or run locally — low memory)
- `consent::PayView`: money (wage, `together`, other loans' amounts) shown only when the reader is the employee
  himself (`employee_of_membership`) or `payroll.run.read` covers the employee's subject (ALL / scoped). Nothing reads
  the step kind. Applied on every path that returns these figures: consent question (figures, check, stored answers),
  `GET /v1/loans/{id}`, the loan list, the loan request response, HR's `missing` list.
- `consent_answer::question`: a decider of the loan's approval request (acted on it, or may decide it now —
  `approvals::requests::is_decider`, any step kind) reads without `loans.loan.read`; everyone else needs the right
  somewhere (403) and on the employee (404 otherwise, same as unknown id). Loan and request loaded in the caller's
  tenant transaction: RLS keeps it in the tenant.
- `answer`: own loan only; others 403 when they may read it, 404 out of reach; the stored answer always takes the
  full figures (own loan, never hidden for him).
- Approval facts (pre-existing T-0154/T-0194): kind, principal, count, first month, `installment_share_bp`,
  warnings — no wage, no other loans. Notifications on consent carry only the decision code.
- Permission matrix: `LOAN_HIDDEN` holds only `GET /v1/loans/{loan_id}/consent` and applies only to roles not
  allowed; no other row changes.
- Tests: `who_sees_the_wage_depends_on_his_rights_not_on_his_step` — direct manager, head of department, role step,
  named person, each without then with `payroll.run.read`; employee, HR with and without payroll read, colleague 404,
  unknown id, decided step still reads.
- OpenAPI/client: nullable `together` / `monthly_wage`, `other_loans`; descriptions only, no example values.

## Not blocking — logged in T-0116 (s553-1..4)
## Not checked
Nothing compiled or run locally; screens not seen; English/Arabic texts not read; the scoped `payroll.run.read`
path (`covers`) has no test; exports/reports module read by search only. Proof = PR ci-gate and main CI after the merge.
