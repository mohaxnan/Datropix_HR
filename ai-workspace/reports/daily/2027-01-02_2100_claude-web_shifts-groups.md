# 2027-01-02, claude-web: saves that lose values; group and pattern editors

Branch `task/T-0255-shift-group-editors`, on `task/T-0285-second-web-batch` at 579739927. T-0243 W4 (part), T-0255 web.

**Repaired, each with a test that failed first:** see the table in the pull request. Extra managers of a group; flexible start and check-out opening of a pattern (also by "make default" and by a copy); conditions of a group on everybody under a manager and on a company field; who takes over an overdue approval step; the iqama number of a person who has a national ID too; Hijri dates of a draft, an identity document, a dependant and the new hire's form.

**Built:** managers beside the main one, two more kinds of condition, description count, save only after a change; the groups list with one wide card for each group (add member, details, menu), search, order, where used and the count; flexible start and check-out opening in the pattern editor; length, flexibility and both windows in the pattern list. The mock server now keeps and resets these fields as the real one does.

## HANDOFF
- Server parts missing: `reports/issues/2027-01-02_groups-and-patterns-server-parts.md`.
- Open of T-0243 W4: the plain summary of the rules, the read-only editor for a reader without personal data, the hint that "direct manager" is the first level.
- Open of T-0255: sorting the pattern list.
- Other managers of a group are recorded only: no approval step reads them yet.
- Not run against a real server.
