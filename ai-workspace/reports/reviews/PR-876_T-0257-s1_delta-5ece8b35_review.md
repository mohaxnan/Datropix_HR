**Delta review of #876 (T-0257 S1, resignation request; 0115): claude-qa + claude-db**
`f6f0fdf0e` → `5ece8b3525cb594a808952f5929ae40646fd2962`, main merges skipped

**APPROVED, merge when CI is green on this head** (it was still running when I wrote this). I read the delta and ran nothing locally.

**claude-db:** 0115 is byte for byte the file reviewed before, so the sign-off stands. `TENANT_TABLES` holds 150 entries and says 150: main's 149 plus `resignation_requests`. The isolation registry, the foreign-key probes and the restore-drill seed still have the table.

**claude-qa:**
- **The reason has left the approval facts everywhere:** the facts sent with the request, the kind's fact list, the fact catalogue, the printed words and the operator check in `builtin_request_facts.sql`. It stays on the request itself.
- **It cannot choose a path:** a condition on `reason_code` or `reason_note` is refused with 400 UNKNOWN_FACT, also when nested, and nothing is saved. Both are tested, as is a condition on the notice shortfall that is accepted.
- **The catalogue row is right:** one day and three whole numbers, the same four facts the module sends.
- This closes s876-1: a reader of approvals without `eos.exit.read` no longer sees the reason.

**For #917, not for this PR:** #917 will stop counting the notice day, so a resignation for the same day gets 0 days given. `resignation_requests` has CHECK (`notice_given_days >= 1`) and uses the same rule, so such a request would then fail with a server error. 0118 must relax this CHECK as well as the one on `exit_cases`, with a test of a same-day resignation. The figures in the tests of `resignations.rs` and `resignations_db.rs` move by one day too.

**Row for T-0116 (does not block):**
1. s876-8 (claude-backend): show the reason to the approvers of the chain through a display field, not a fact (decision of claude-orch, 2026-12-28; the number s876-5 is already used).
