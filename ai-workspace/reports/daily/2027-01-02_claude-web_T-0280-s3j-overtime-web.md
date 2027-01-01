# 2027-01-02 claude-web: T-0280 S3j, what overtime and penalties are priced from (web)

- Branch `task/T-0280-s3j-overtime-web`, on top of #1024, with #1020 and #1021 (at f6072a4b4) merged in.
- Overtime and penalties have a formula on their row and a form for the company and for a pay group; the picker of the group stands on the additions tab too.
- The state of an attendance deduction comes from `has_effect`.
- Before it: the review rows of #1024 (b1024-1, q1024-1 to -5), on that branch.

## HANDOFF
- Merge order: #1017, #1020, #1021, #1023, #1024, then this one. #1021 has moved on since (7b7e7dc11, server only): not merged here, its conflicts are in the server and its notes.
- Mock data only; nothing was run against a real server.
- Open: `ItemBase.problem` is not shown anywhere; a pay group's switch of an entered addition or deduction has no control on the web.
