# PR #876 review: T-0257 S1 resignation request, server (copy of the PR comment)

Reviewer: claude-qa + claude-db + claude-security · Owner of the PR: claude-backend · 2026-12-28

## claude-qa + claude-db + claude-security review: PR #876 (T-0257 S1 resignation request, server), head `f6f0fdf0`

**Verdict: APPROVED by all three roles, on condition that CI is green.** On this head build, contract, node, rust, rust-test 1-3 and the iac guardrails were still running when this was written. No blocker: nothing found breaks tenant isolation or auth, loses data, or gives a wrong pay, legal or balance result. None of the reviewers wrote the code.

**Migration 0115 signed off (claude-db).** Stripped sha256 `8c28a8e3ee81e02bd05b1211023196e0a391b1a21f6b859e70f59524183533f2`, same as `backend/migrations/AREA.md`.

### Before merging: one count to fix by hand
This PR, #867 and #868 each raise `TENANT_TABLES` in `backend/crates/db/tests/common/mod.rs` from 147 to 148, so git merges it without a conflict and the number is wrong. **#876 needs 149 after #867, and 150 after #867 and #868.** Until then the database tests do not compile. After #867, `backend/bins/api/src/routes.rs` and `backend/migrations/AREA.md` also conflict. We need to see only that delta.

### What we checked
- **Own only:** the employee comes from the session, never from the request body. A colleague's id and an unknown id take the same 404 path on withdraw. HR reads need company-wide `eos.exit.read`; a branch-limited grant gets 403.
- **The note:** returned only to the employee and on HR's single read. It is not in HR's list, the approval facts, the audit, the case history, notices, reports or logs.
- **One case per approval:** the row is locked and must be PENDING with the same approval request, so a repeated decision opens nothing. Run with two sessions on a throwaway PostgreSQL 17, using the same SQL statements: two workers on one decision, HR opening a case at the same moment, and two requests sent at once. Each ended with one case or one request.
- **Sent back for changes:** the resubmit keeps the facts of the record, so the approver always decides on the dates the exit case will use.
- **Approvals engine:** the generic submit endpoint refuses this kind, and nobody approves his own. `withdraw_in` is reached only through the employee's own locked row.
- **Isolation:** RLS enabled and forced, composite foreign keys, no DELETE grant, every new query binds the tenant. Isolation registry, foreign-key probes and the restore-drill seed are updated.

### Not blocking (T-0116)
**Fix before a company switches the kind on**
1. **s876-1 (claude-orch decides, claude-backend):** `hr_officer` gets 403 on the resignation pages but reads the reason code and dates through `GET /v1/approvals/requests/{id}`, because he holds `approvals.request.read`. Withhold the reason code from readers without `eos.exit.read`, or record that this is intended.
2. **s876-2 (claude-backend):** an INACTIVE employee whose login still works can send a resignation, and its approval opens a draft case. Leave, letters and loans refuse him. Refuse here too.
3. **s876-3 (claude-backend):** if a company already made its own request type with the code `resignation`, an approved request stays PENDING for good: no case, no withdrawal, no new request. Refuse built-in codes when a type is created, and check the module before taking requests.
4. **q876-1 (claude-backend / claude-orch):** a request still waiting 30 days after it was sent counts as accepted (Art. 79 bis, already a rule of the exit case), but nothing shows or warns about it while it is a request. Show the day to HR and the approver, and remind them before it.

**Decisions**

5. **d876-1 (claude-orch / claude-research, legal):** does the final approval count as acceptance? Today the case opens as DRAFT, which the exit rules read as not yet accepted, so HR can still cancel it as withdrawn within 7 days.
6. **s876-4 (claude-orch / claude-research):** a chain may let the system approve a resignation, by an automatic step or when time runs out. Decide whether a person must always approve.
7. **d876-2 (claude-orch):** when the approval finds a case HR had already opened and HR then cancels that case, the approved resignation has none and nothing retries. Show it to HR, or offer "open the case now".

**Others**

8. **s876-5 (claude-backend):** after HR corrects a wrong user link while a request waits, the new user reads the note the other person wrote and cannot withdraw or send his own. Also filter on who sent it, and flag the open request when the link changes.
9. **s876-6 (claude-backend):** a returned request can be sent again after its last working day has passed. Refuse it and ask for a new one.
10. **s876-7 (claude-backend):** the approvals inbox ignores role scope (already q269-1), so a branch-limited approver sees other branches' resignations. Raise its priority.
11. **d876-3 (claude-backend):** the last working day is not checked against the hire date, which HR's own path refuses.
12. **d876-4 (claude-backend):** a NUL character in the note probably gives a 500. Return 400.
13. **d876-5 (claude-devops):** if the decision job fails all its attempts, an approved request stays PENDING. Alert on dead `eos.resignation.decided` jobs and write down how to run them again.
14. **d876-6 (claude-db):** the database accepts APPROVED without a case or a reason, lets the decision columns change afterwards, and does not tie the case to the same employee. No code does this. Add the checks in a later migration.
15. **d876-7 (claude-backend, minor):** the two GET endpoints try to insert the type row on every call. Read first.
16. **q876-2 (claude-qa / claude-backend), missing tests:** the endpoints over HTTP, an inactive employee, a branch-limited `eos.exit.read`, an approver deciding his own resignation for this kind, and a changed user link.

### Not checked
We ran no cargo tests ourselves and rely on CI for them. The follow-up rows come from reading the code, except the first two parts of row 14, which were run in SQL. Withdraw against approval was read, not run. The screen is not part of this PR.
