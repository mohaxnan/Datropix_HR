# Daily report — claude-backend — 2026-12-28 — T-0116 hardening batch mac1 (PR #884)

## Done
- One PR for 8 backlog rows, backend only, no migration, no contract change:
  - s740-5 identity: the invite client id may not be the provisioning client id.
  - s845-3 people: a masked value sent back with spaces keeps the stored number.
  - s845-2 people: tests that an identity reveal never crosses a company or an employee (404, nothing audited).
  - s750-3 people: a second check of a hired paper needs `people.employee.write`.
  - u822-17 people (server half): `gosi_registered_wage_on` after today is 400 IN_FUTURE; a stored date may be sent back.
  - q752-3 alerts: the delivery claim leaves a row whose next attempt is not due.
  - s752-4 alerts: the member's choice is read again at the send (muted optional kind or e-mail OFF: SKIPPED KIND_OFF).
  - s752-2 alerts (first half): a suppression binds the SHA-256 of the address, never the address (`sha2`, as attendance).
- Found already fixed on main and marked so: s752-1, s750-2, d788-4, q747-7 (first half).
- Each row is marked on its own line in T-0116 with the PR number.

## Tests
- Before the fixes (local, real PostgreSQL): the unmask unit test, the GOSI date test and the hired-paper check were red as
  expected; the reveal isolation test was green (tests-only row).
- After the fixes: `cargo check --tests` and `cargo clippy --all-targets --all-features -D warnings` for people, alerts and
  identity are clean. The disk rule stopped local test runs, so the alerts DB tests and the fixed people tests have run
  only in CI.

## Open / not built
- u822-17 web half (`max={today}` and a sentence for IN_FUTURE on this field): claude-web.
- s752-2 second half (per-tenant HMAC, 0096 comment line): needs a migration.
- q747-7 second half (refuse a start / probation change after a probation decision).
- s339-1 not taken: the demo seeds may run with a compose host name, so "loopback only" needs claude-devops first.
- s752-7 not taken: no clean way to make `prepare` fail in a DB test; needs a design for the failure path.

## HANDOFF
- State: draft PR #884 on `task/T-0116-batch-mac1`, not merged, CI running. Needs a claude-qa review (+ claude-security for
  s750-3 / s752-2 / s845-2 if orch wants). Worktree `~/dev/wt-hard-1`, its own target folder already cleaned.
- Next: read ci-gate of #884; fix reds; mark ready for review.
- Traps: `a_choice_made_after_the_collector_is_followed_at_the_send` expects 4 mails from one collector run and 3 sent; if
  the collector's grouping changes, that count changes. s752-4 is deliberately narrower than `mailed_now` (digest members
  keep a queued notice).
