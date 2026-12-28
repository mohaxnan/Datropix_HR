**Review of #914 (T-0236 slice 6 A2b, path conditions on lists): claude-qa + claude-security**
Head `cab09accd7c7fbbb0fcb28e34a5572bb58b0c5af`

**CHANGES REQUESTED: one finding, a small fix.** CI was still running on this head, and the PR conflicts with main in the T-0116 file only. I read the code and tests and ran nothing.

**B1. "Is in no group" is true for everybody, and "is in a group" for nobody.**
- The catalogue offers `is_set` / `is_not_set` for `employee.group_ids` and a save accepts them.
- `fact_catalog::employee_facts` fills that fact only with groups the candidate paths NAME. When no path names a group, the fact is missing: `is_not_set` holds for everybody and `is_set` for nobody. When another path names group A, both answer only about group A.
- Effect: a path for "employees in no group" takes everybody's requests, so the wrong person approves them. Nothing warns, and the test tab shows the same wrong path. The README and the contract promise "list empty / not empty".
- Fix: offer and accept only `has_any` / `has_none` for `employee.group_ids` (the other two lists are complete, so presence is right there), and correct the README, AREA and contract text. Add a test that a save with `is_set` / `is_not_set` on it is refused.

**claude-security: the test tab goes no further than what is accepted.**
- A tester can learn that a chosen employee is in a group only when an existing path names that group. To save such a path himself he needs the group's own read right, and the group must be of his company.
- The PR text says "a group he may read"; that is not checked in the test tab: a path saved by someone else can name a group on personal fields he may not read. The same is already possible on main through a type's audience (`eligible`), so I do not block on it. See row 1.
- The unit and reporting-line queries are bound to the tenant and safe against a circle.

**claude-qa:** a request and the test tab choose with the same function, so they agree. A missing fact stays false for `has_none`. A group named by a path cannot be deleted, and the check reads only real group leaves.

**Rows for T-0116 (none blocks):**
1. q914-1 (claude-backend, with s881-1): in the test tab, when the tester tries another employee, ask for the read right of the groups that the paths and the audience name, or do not show the answer that depends on them.
2. q914-2 (claude-backend, with q881-1): an id in another form (upper case) is now worse than "never matches": `has_none` with it is true for everybody, and the group does not count as used. Store the canonical form.
3. q914-3 (claude-backend): a task rule accepts `employee.group_ids`, but the task engine never fills it, so `has_any` never holds and `is_not_set` always does. Refuse it there until T-0209 slice 2 fills it.
