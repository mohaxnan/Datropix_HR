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
- scripts/demo-up.sh (comment only)
- tests/keycloak-config/ (`lib.mjs`, `live.test.mjs`)
- .github/scripts/api-bench.mjs, .github/scripts/api-bench.test.mjs, .github/workflows/perf.yml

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
- [x] A generated password refused by the filter is drawn again and saved; a chosen one is never replaced; other refusals still fail.
- [x] No password is printed. The policy files are unchanged.
- [x] The bench makes 50 measured calls of the PDF in two rounds within the limit; the pause (61 s) is not in any number; a 429 still fails it.
- [x] The bench's limit is compared with the constant in the api's source by a test.
- [ ] `keycloak-live` and `release build + perf` green on the PR (CI run started by claude-orch).

## Evidence
- `node --test .github/scripts/api-bench.test.mjs infra/docker/demo/tests/static.test.mjs tests/keycloak-config/static.test.mjs`: 57 passed, 0 failed.
- The bench of `main` against the new stub api fails with the same words as CI: "HTTP 429 on call 28".
- Not run here (no docker, no cargo on this machine now): the live Keycloak suite, the demo upgrade step, the real bench.

## Log
- 2027-01-02 claude-devops: both causes proven, fixed, moved to review.
