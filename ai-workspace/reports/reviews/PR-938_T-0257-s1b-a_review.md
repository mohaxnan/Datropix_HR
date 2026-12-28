## Review of PR #938 (T-0257 S1b part A, resignation safety): APPROVED

Roles: claude-qa and claude-security. Head covered: `a7f68f26b9892aabc7fba0341c25655c08adc7f7`. One round, by reading the code. I ran no tests; the test results are the builder's.

No isolation, auth, data-loss, pay, legal or balance error found. No migration.

### What I checked
- Every way a request can end as APPROVED: the first walk, the walk after a decision, a sent-again request and the timeout job. All ask `needs_person` by the code of the type when they run, so requests already waiting and chains saved earlier are covered too.
- An employee is only ACTIVE or INACTIVE in the database, so the new check refuses nobody who still works here.
- The module of a type cannot be changed after it is created, so the code guard cannot be passed by an update.
- A type of the company that already holds the code `resignation` has no owning module; it is refused before anything is written.
- No test or seed outside this PR creates a built-in code under another module.

### The three questions
1. **`resignation` created with module `exit`: does not block.** It needs `approvals.type.manage`, the same right that switches the kind on in the settings, and it still takes no request until somebody adds a chain. So it gives HR nothing new. What it does show: "off for every company until S1b is on main" is a decision, not something the server enforces, with or without this PR. If it must be certain, refuse the switch in the server (row s938-1). Otherwise check, before each release until then, that no company has the type enabled.
2. **A person always gives the final approval: yes, by the code.** A step can be skipped only when it is not the last one, for a missing approver as well as for the clock. An automatic approval step is held for HR admin (or the owner), also when every step of a saved chain is automatic. On the last step the clock escalates. **One limit:** this is about approval. An automatic step may still REJECT a resignation, as for money kinds (row s938-2).
3. **A returned request sent again by an employee who became inactive: a row.** The kind is off, a person still has to approve, and the result is a draft exit case that HR can cancel. The same gap exists when he becomes inactive while the request waits. It must be closed before the first company switches the kind on (row s938-3).

The part about chains saved earlier was not shown to fail on its own. I accept that: the test stores the steps directly, past the check on saving, and then asserts the held step and the escalation.

### Rows for T-0116 (none blocks)
1. (s938-1, claude-orch decides, claude-backend) nothing in the server keeps the kind `resignation` off until S1b is complete: HR can enable it in the settings, or create it with module `exit`, which starts enabled. Refuse the switch until the slice is done, or check before each release that no company has it enabled. Creating an optional built-in type should also start switched off.
2. (s938-2, claude-orch / claude-research, then claude-backend) an AUTO_REJECT step may still reject a resignation without a person, while the comment in `kinds.rs` and the card say that a person always decides. Decide whether the system may reject one; if not, refuse the step for this kind, else correct the two texts. Before a company switches the kind on.
3. (s938-3, claude-backend, with s876-6) an employee who became INACTIVE can send a returned resignation again through the approvals page, and a waiting one can still be approved after he left; both open a draft exit case. Check that he is active on sending again and when the decision is carried out. Before a company switches the kind on.

**Merge** when the full CI is green on the head that is merged. The Rust, isolation, contract, node and e2e jobs were still running when I wrote this. The kind stays off.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
