## Review of #901 (T-0254 S5 server, team leave calendar) @ `73cfa8c03`: APPROVED when CI is green

claude-qa + claude-security, one round. Nothing blocking. Code and tests read; I ran nothing locally. CI was still running when I looked, with no failure.

### Checked and good

- **Reach:** each person is judged by the same rule as a read of one employee (`Grants::covers` on the subject from the people directory), only read for many at once. The page query then takes exactly those people. No right gives 403.
- **Own leave is always there:** correct, and not a new right. `GET /v1/leave/requests` without an employee already gives the same caller their own requests. It is the employee linked to the caller's own membership; a caller linked to nobody gets nothing extra. Only the list asked with their own employee id refuses a TEAM grant.
- **Private leave types:** the masking of the list runs before any type name is read. A masked row has no type version left, so its name cannot follow. Order and paging use only the start date and the request id. The caller sees the real type of their own leave, as in the list.
- **Companies:** every query filters by tenant, and a test covers both directions.
- **Range:** at most 62 days. The 365-day look-back cannot lose a leave: a CHECK of the table limits a request to the same length.
- **Answer:** no note, event date, paper, pay or balance.

### Not blocking (rows in T-0116)

1. s901-1: a masked leave still shows its counted dates and number of days, and a long one can hint at its type. The list does the same per employee, but the calendar shows it for a whole team at once. Decide for both reads whether a masked leave should show only its first and last day.
2. q901-1: the right to see a private type is checked one employee at a time. A page can hold up to 200 people with private leave. Read them together if the calendar gets slow in large companies.
