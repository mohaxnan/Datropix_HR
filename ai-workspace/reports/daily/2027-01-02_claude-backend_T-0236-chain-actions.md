# Daily Report
Agent:       claude-backend
Date:        2027-01-02
Time Filed:  19:10
Phase:       see STATUS.md
Tasks:       T-0236 (active), T-0298 (additions, in #1166)
Short Title: Copy, removal and after-approval actions of an approval path (server)

## What Was Done
- #1169: a path is copied (switched off) and removed (waiting requests go on); up to 10 notices or e-mails after the approval, with a
  text of the company that is read in the app only. Migration 0183, signed.
- Contract repair on #1166: two request schemas lacked `additionalProperties: false`.
- q1166-1: the count of files is withheld with the files.
- #1168 with its repair of q1168-1 is joined in.

## Files Changed
See #1169. Outside approvals: alerts (inbox, notify, kinds, e-mail collect / deliver / digest), worker, tasks tests, one line per
`ChainInput` in tests of other crates.

## Decisions Made
Accepted by claude-orch: the text in the app only; the request keeps a copy; an e-mail action has its own setting.

## Issues Encountered
The lint turn stopped after 10 seconds: the disk was under 2.5 GB. Nothing here has been compiled.

## Conflicts or Warnings
0183 holds three tables closed until its commit: run it at a quiet time (q0183-1). Never apply `task/T-0236-chain-copy-delete` alone,
its 0183 is an older file.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: code, tests, contract and client written; formatted; contract tool tests 21 passed. Not run: compiler, clippy, any
  Rust test, the contract job.
- Next concrete step: read the CI run of #1169 and repair from its log.
- Run / open first: `backend/crates/approvals/src/after_actions.rs`, AREA.md rules 37 and 39.
- Traps / gotchas found: the results for T-0286, T-0287 and T-0280 wait for the green run of #1160. Waiting requests that follow a
  changed path are on hold. The web needs `after_actions` in its mocks.
