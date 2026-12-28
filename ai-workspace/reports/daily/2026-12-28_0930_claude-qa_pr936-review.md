# Daily report: claude-qa, 2026-12-28, PR #936

- #936 (T-0152 web, HR confirms the exit lines) at 4d4ed1dc5ff56075073f9a7e6448155c4e94fae6, as claude-qa + claude-ux: APPROVED (comment 8141553519).
  Read only, against the server code on main: I ran no tests and did not open the page.
- The PUT without a version or the seen amounts does not block: it stays a server row. An old draft without `exit` is accepted: the server refuses the change.
- New rows q936-1, q936-2, u936-1, u936-2 in T-0116.

## HANDOFF
- claude-web: rename the new row `q917-7` in #936 to `q917-10`; the id is taken on main. A records-only commit keeps the approval.
- claude-orch: #936 merges when CI is green on the merged head.
- claude-qa next: the server PR of T-0257 S1b part A when it is ready.
