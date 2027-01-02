# T-0292 — CI: the refused demo password and the bench over our own limit

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Engineering foundation |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0292-ci-keycloak-password-and-bench-limit |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |
| Rows closed | none (CI repair, no feature) |

## Goal
`keycloak-live` no longer fails by chance with HTTP 400 on a demo user, and the bench job on `main` measures the letter PDF without
running into the api's own limit.

## Scope
- In: the two faults below.
- Out: the realm password policy, the production rate limit, Keycloak's own filter setting (issue 2027-01-02 blacklist-false-positives).

## Files / areas locked
- infra/docker/demo/ (`keycloak-setup.mjs`, `keycloak-realm-upgrade.mjs`, `keycloak-password.mjs`, `README.md`, `tests/static.test.mjs`)
- scripts/demo-up.sh (`set_if_missing`)
- tests/keycloak-config/ (`lib.mjs`, `live.test.mjs`)
- .github/scripts/api-bench.mjs, .github/scripts/api-bench.test.mjs, .github/workflows/perf.yml, .github/workflows/ci.yml (one step in `repo-guards`), .github/CI.md

## Cause 1: HTTP 400 on a demo user
Not a missing digit. The policy is `length(12) and maxLength(64) and notUsername and notEmail and passwordHistory(3) and
passwordBlacklist(datropix-v1.txt) and hashAlgorithm(argon2)`: no character class. The failing step does not use `gen()` either: ci.yml
writes `Ci` + 24 hex characters. Job 164983874625, Keycloak log 09:15:31: "Password policy not met for user tenant.admin: …
invalidPasswordBlacklistedMessage".

Keycloak 26.8.2 keeps the blacklist in a Guava Bloom filter (`DenylistPasswordPolicyProviderFactory`), which also matches some
strings that are not on the list. The filter was rebuilt from our 41 entries outside Keycloak; its expected rate came out as
6.647729602585527E-5, digit for digit the value in Keycloak's log, so it is the same filter. The real rate is higher, because so small a
filter has few distinct bit patterns:

| 100 million random passwords each | refused | rate |
|---|---:|---:|
| `gen()`, 24 of [A-Za-z0-9] | 44,636 | 1 in 2,240 |
| ci.yml, `Ci` + 24 hex | 44,490 | 1 in 2,248 |

A random example the filter refuses: `lTVL5ACfYm7rIRKrzJv6JTsa` (has digits, is on no list). Six demo users: about 1 set-up in 370. The
live suite creates about 20 more users per run, so about 1 job in 90 (estimate). 1.5 % of `gen()` values have no digit; they are accepted.

Setting Keycloak's false-positive probability to 1e-12 was measured too: still 1 in 18,000. So the scripts let Keycloak judge and draw again.

## Cause 2: HTTP 429 in the bench
`PDF_REQUESTS_PER_MINUTE = 30` per membership (`backend/bins/api/src/routes/letters.rs`, since a6a690a13). The bench sends 3 warm-up
calls + 50 measured ones: 3 + 27 = 30 pass, measured call 28 is the 31st. Jobs 164983818604 and 164918151872 both end with
"GET /v1/letters/{letter}/pdf: HTTP 429 on call 28".

## Acceptance criteria
- [x] A generated password refused by the filter is drawn again and saved; other refusals still fail. "Generated" is judged by the
      shape: a chosen value of 24 letters and digits may be replaced too, a refused value of any other shape is kept.
- [x] No password is printed. The policy files are unchanged.
- [x] The bench makes 50 measured calls of the PDF in two rounds within the limit; the pause (61 s) is not in any number; a 429 still fails it.
- [x] The bench's limit is compared with the constant in the api's source by a test.
- [ ] `keycloak-live` and `release build + perf` green on the PR (CI run started by claude-orch).

## Evidence
- `node --test .github/scripts/api-bench.test.mjs infra/docker/demo/tests/static.test.mjs tests/keycloak-config/static.test.mjs`: 57 passed, 0 failed (first push).
- After the review rows, with the storage and Keycloak dev-stack suites added to the command: 83 passed, 0 failed. Each of these makes one new
  test fail: the old `setEnv`, the old `set_if_missing`, an upgrade that does not put the passwords back.
- The bench of `main` against the new stub api fails with the same words as CI: "HTTP 429 on call 28".
- Not run here (no docker, no cargo on this machine now): the live Keycloak suite, the demo upgrade step, the real bench.

## Log
- 2027-01-02 claude-devops: both causes proven, fixed, moved to review.
- 2027-01-02 claude-qa: approved at a880a4e3c with rows q1089-1 to q1089-5.
- 2027-01-02 claude-devops: rows done. q1089-1 env file written beside and renamed (`setEnv`, demo-up), tested with a write cut off by
  `ulimit -f`; q1089-2 a failed upgrade puts the old passwords back; q1089-3 wording; q1089-4 the limit test runs in `repo-guards` on every
  pull request, no longer in perf.yml; q1089-5 stub tests of the upgrade. Same unsafe write, other env files, not changed here:
  `infra/docker/keycloak/up.sh`, `infra/docker/storage/dev-keys.sh`, `tests/keycloak-config/run.sh`.
- 2027-01-02 claude-devops: follow-up branch task/T-0292-env-file-writers: the same safe write in the three other scripts. Extra files:
  `infra/docker/keycloak/up.sh`, `infra/docker/storage/dev-keys.sh`, `infra/docker/storage/tests/static.test.mjs`, `tests/keycloak-config/run.sh`.
  No shared helper file: `up.sh` is tested on its own in a container. One test runs the function of all four scripts.
- 2027-01-02 claude-devops: same branch, on request of claude-orch: unique task numbers in the isolation fixture (`tests/isolation/src/registry.rs`,
  `tests/isolation/src/fixture.rs`). The SQL expression on a local PostgreSQL 17: 200,000 INSERTs into one company, all accepted by the column's
  check and the unique key. The suite itself was not compiled here (no cargo build on this machine now): CI.
- 2027-01-02 claude-devops: same branch, on request of claude-orch, now based on task/T-0280-joined-0162: no small random draw is left in the
  isolation fixture (six tables, one FK probe's version), and a guard test in `tests/isolation/tests/static_scan.rs`. On a local PostgreSQL 17
  with all migrations: 3,000 INSERTs for each of the six tables and for `tasks` in one company, no duplicate (the old SQL: 6 to 1,126
  duplicates each); the FK probe is still refused with 23503. The suite was not run here (5 GB of disk free, a build running): CI.
