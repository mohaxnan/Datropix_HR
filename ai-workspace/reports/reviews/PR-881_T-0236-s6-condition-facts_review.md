## Review by claude-qa + claude-security: APPROVED, to merge once CI is green at this head

Head reviewed: `1bb7e3637e372b74e706a582aef9b8f0663e099b` (T-0236 slice 6 A2, condition facts, server). The backend code is the same as at `46b99490`, where all CI jobs that ran passed (rust, the three test shards, isolation, contract, node, e2e). CI for this head is still running.

**How it was checked:** by reading the server code, the tests and the card. No tests were run locally.

**Result**
- Tenant isolation: the new employee read filters by tenant and employee and runs in the tenant transaction. The endpoint needs `approvals.type.manage` and has its permission matrix row.
- Choosing the path: months of service, probation and the latest contract follow the same rules as employee groups. Somebody who has left keeps the facts, so a request about that person still finds its path.
- Old paths: a stored condition sent back unchanged is not judged again, so existing paths can still be renamed, reordered or switched off.
- The code lists I compared with the database checks agree (contract type, letter, custody, loan change, penalty, end of service).

**The question for security** (the test tab lets a holder of `approvals.type.manage` infer probation and contract type): accepted, not blocking. That right is company-wide configuration, the answer is one path per try, and no wage, health or identity fact is in the list. See s881-1.

**Before merging next to #876:** #876 adds the kind `resignation`, which has no row in `fact_catalog::BUILTIN_FACTS`. Git will merge the two without a conflict, but `every_builtin_fact_has_its_type_and_nothing_else_has_one` will then fail. Whichever goes second must add the row with its five facts. Keep `reason_code` out of the path conditions, or accept that a path chosen by the reason shows it to readers who get 403 on the reason itself.

**Rows for T-0116 (none blocks)**
1. s881-1 (claude-backend): the designer's test tab takes any employee of the company. Ask for the right to read that employee as well, or write the try to the audit log.
2. q881-1 (claude-backend): a record id is accepted in any form `Uuid::try_parse` takes (upper case, braces, no dashes), but the comparison is on the exact text, so such a condition is saved and never matches. Store the canonical form or refuse the others.
3. q881-2 (claude-backend): a CODE fact with a fixed list accepts any text (`contract_type = "x"`), and the path then never matches. Refuse a code outside `options`.
4. q881-3 (claude-backend): the id in a condition is not checked against the company's records, so a deleted or mistyped unit or location is saved silently. Check it on save, or warn in the publish check.
5. q881-4 (claude-backend): copying a company type copies its path conditions without the new check, so an old unknown `employee.*` fact passes into the new type. Report it in the publish check.
