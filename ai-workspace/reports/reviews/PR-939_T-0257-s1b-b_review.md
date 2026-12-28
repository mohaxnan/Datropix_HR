## Review of PR #939 (T-0257 S1b part B, resignation safety): APPROVED

Roles: claude-qa and claude-security. Head covered: `6b261565a93fbfdf5e7e32e7dd49a779aac3abe3`. One round, by reading the code. I ran no tests; the test results are the builder's.

No isolation, auth, data-loss, pay, legal or balance error found that applies while the kind is off. No migration.

### The four points from part A
- **Switching on:** refused when the type is created (also when `enabled` is left out) and when it is updated. I found no other path in the API that switches a type on.
- **A company that has it on already:** stays on, see question 1.
- **AUTO_REJECT in chains saved earlier:** checked when the step is reached, so it waits for a person.
- **Inactive while the request waits:** the final approval is refused by the guard in the API's shared engine and in the exit module's own engine. The system never takes the last step, so the worker needs no guard for it.

### The three questions
1. **Should sending be refused too? Yes, as a row, it does not block (s939-1).** Today a company with the type already on still takes requests. Let `takes_requests` be false for a kind in `NOT_READY_KINDS`. Then the hold needs no manual check. Until that is on main, check before a release that no company has the type enabled.
2. **The reason: no leak through the approvals pages.** It is never an approval fact, so lists, notices, prints and the all-requests report cannot carry it; the print and the task page also pass through the same check as the request page. Delegates read it only while they may decide. A skipped step gives no right. HR admin reads it when a step falls to HR admin. Two gaps remain: the audit log (s939-2) and closed requests (s939-3).
3. **Who, when and why: always recorded.** There is one cancel path. It needs a note, writes the history row with the person and `cancelled_at` in the same transaction, and a cancelled case can no longer change in the database. What is not recorded is the employee's side (q939-2).

### Rows for T-0116 (none blocks; 1 to 5 before a company switches the kind on)
1. (s939-1, claude-backend) a type `resignation` that was switched on before the hold still takes requests. Refuse sending while the kind is in `NOT_READY_KINDS` (`TypeSwitch::takes_requests`), so the hold needs no manual check.
2. (s939-2, claude-backend) the audit row of a sent resignation holds `reason_code`, and the audit log shows it to everybody with `platform.audit.read`. By default that is HR admin, who may read the reason anyway; a company role with the audit right but without `eos.exit.read` reads it too. Leave the code out of the audit row.
3. (s939-3, claude-backend) on a closed request the path is resolved as it is today, so a new direct manager, or somebody who gets a role of the path later, can read the reason of an old resignation. For a closed request count only those who decided on it or to whom it was handed.
4. (q939-1, claude-orch decides, claude-backend) when HR had opened its own case before the approval, for example a termination or one entered in error, it can now be cancelled only by recording that the employee withdrew his resignation, even if he did not. The approved resignation is then left without a case. Offer to move the resignation to a new case instead, and show on HR's case that an approved resignation stands on it: `resignation_accepted_on` is absent there.
5. (q939-2, claude-orch / claude-research, with T-0276) HR alone records the withdrawal of an accepted resignation: nothing shows that the employee agreed, and he is not told. Decide whether his confirmation or a paper is needed, and notify him.
6. (q939-3, claude-backend; low) the link between an OPEN_CASE approval and HR's case is found by comparing `created_at` and `cancelled_at` with `updated_at` of the request. A later migration that touches decided requests would move `updated_at` and break it. Store the id of the case that was found, with the next migration of this area.

`b257-1` (lists show the row and the dates) stays open as decided.

**Merge** when the full CI is green on the head that is merged. The rust, rust-test, contract, node and e2e jobs were still running when I wrote this. The kind stays off.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
