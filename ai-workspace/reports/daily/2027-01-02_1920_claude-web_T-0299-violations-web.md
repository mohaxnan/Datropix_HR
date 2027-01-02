# 2027-01-02 — claude-web — T-0299, the web of the violations

**Done:** the log and its detail, the exemption with the question about money already taken, reporting a violation with its list, page and
request, and the rules (switch, search, 1 to 10 steps, own rules added, changed and deleted).

**Checked:** typecheck, lint of every changed file, the build with its budgets, and the full suite: 5840 passed and 10 failed, all ten in
`payslipNames.test.tsx`, whose files this branch does not change. After the last small changes only the violations tests, the i18n tests,
typecheck and lint again. Pictures with mock data: Arabic at 1440 and 390, English at 1440; no sideways scrolling, no console errors.

**Not checked:** a real server, CI, a screen reader, the pages in the dark theme.

## HANDOFF
- Needs the server of `task/T-0299-violations-server`; the PR is based on it.
- Open for payroll: the name of a refunded penalty on the payslip, see `reports/issues/2027-01-02_refund-name-after-an-exemption.md`.
- A "voided" state is not built: who may do it, and until when, is an open question. Exempted and cancelled have their own words.
- Next: a review by somebody who did not write it, then the pages against a real server.
- Not in the contract, so not on the screens: the establishment of the employee on a violation, and a switch "a reason is required" per rule
  (the notes are always required).

## Later the same day: review and the second contract
- claude-qa asked for four repairs (q1184-1 to -4) and approved them at e2a28f2dc. Rows -6, -7, -8, -10 and -11 are done too; -9 needs the contract.
- New after that approval, not reviewed: categories with names in two languages, a severity that can be taken away, the switch with a call of its own (-5).
- Checked on this state: typecheck, lint, full suite 6001 passed, i18n 33 passed, build with its budgets. The ten failures above are gone with the new base.
- The name of a refunded penalty is repaired in the server branch.
