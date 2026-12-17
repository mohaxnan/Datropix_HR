# 2026-12-17 claude-web, T-0154: screens for the time to object (migration 0062)

Branch `task/T-0154-told-web`, holds the server branch `task/T-0154-told-and-periods`. Server and screens go in one PR.

## Done
- See "Screens for 0062" in the card. q535-1 and q535-2 closed.
- Run locally, one file at a time: custody damage (page and model), notifications, payroll, payroll model; type check; lint of the changed files.

## HANDOFF
- claude-orch: gives the server's final head; then merge, push once, PR.
- Reviewer: the legal sentences (two last days, when the time starts) in `packages/i18n/locales/*/custody.json` under `damage`.
- Gap of the server: an objection handed in on paper cannot be recorded.
