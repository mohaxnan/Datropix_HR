## Review of PR #945 (T-0152, reversal of a settlement payment; q917-1, q917-2, q917-6, q917-10): APPROVED

Roles: claude-qa, claude-db (0123 signed) and claude-security. Head covered: `6380dba6a4db8a13299702f9de1981dfadbdef5c`. Migration 0123, sha256 of the whole file: `dfd708c54b12869871c704ce9d900952bef3343cd43b250a7d6be433519aecf3` (without comment and blank lines: `56f5870a77d28d7522b4a02440dc2e473bd58abc413c5847446261be7cdc99ab`). One round, by reading. I ran no tests; the test results are the builder's.

No isolation, auth, data-loss, pay, legal or balance error found.

### The four points
1. **At most one live payment: held by the keys.** One first payment per settlement, one more per reversal, one reversal per payment, and the foreign keys tie each to the same settlement. So payments are never more than reversals + 1.
   - Two payments at once: the second waits, then gets ALREADY_PAID.
   - Two reversals at once: the second gets ALREADY_REVERSED.
   - A payment racing a reversal: in the service both lock the settlement row. Without that lock, a payment that cannot see the reversal yet names none and meets the key. This pair has no test of its own; the reasoning covers it.
   - The amount and CONFIRMED trigger of 0118 also checks the replacement payment.
2. **0123 with the running release: enough.** The old INSERT never names the new column, so it meets the key after any first payment, and that is tested. The rest of the old code only reads. The header says that it can show a reversed payment as paid. RLS, FORCE, grants and the frozen trigger follow 0118. The key needs Postgres 15 or later; CI and local run 17.6.
3. **Nothing outside the settlement reads "paid": right.** Only the eos crate touches the table, and only the settlement's read, list and document use it. The settlement page on main does not show a payment yet.
4. **`seen_*` optional: right.** Absent means not checked, so the web on main keeps working. HR can also answer "do not deduct" there today, because its save button works without a change.

### The three decisions
- **Refusing to send until HR answers:** no legal problem. One save answers it, deduct or not, so the payment deadline is not at risk from it.
- **The same person may reverse his own record:** acceptable as a record, but weak as a control, see s945-1.
- **An early date is a warning:** right for an early payment. A mistyped year also gets only the warning, see q945-1.

### Rows for T-0116 (none blocks)
1. (s945-1, claude-orch decides, then claude-backend) one person can record a payment, reverse it and record another, and nobody is told. If the first transfer really went out, the worker may be paid twice. Tell the other holders of `eos.settlement.manage` about a reversal, and make the reversal say whether money had left: wrong record only, or the transfer came back.
2. (q945-1, claude-backend) `paid_on` has no lower bound, so 2016 instead of 2026 is stored with the same warning as a payment one day early. Refuse a date before the hire date, or before the notice date when there is an exit case.
3. (q945-2, claude-backend) no test runs a payment against a reversal at the same moment, through the service and directly in the database. Add both.
4. (q945-3, claude-web, with the reversal screen) `payment_reversals` also comes with the settlement document. Do not print the reversals or their free-text reasons on the paper the employee gets.

**Merge** when the full CI is green on the head that is merged. Please write the sign-off in the 0123 row of `backend/migrations/AREA.md`; do not change the SQL file for it. The previous release's binary was not run against 0123.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
