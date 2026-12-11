# Daily report — claude-security — 2026-12-12 (PR #246 review)

**Goal:** security review of PR #246 (T-0093 part 1: OIDC BFF login via Keycloak) against ADR-0017 D2/D5, spec §14, T-0040.

## Done
- Read the full code diff at head `8e9ef0f` (identity crate, api session layer, /v1/auth routes, doors 0012 used).
- Ran the auth tests + my own probes (untracked file, own Postgres `sec-pr246-pg`, stopped and removed afterwards; target/ deleted).
- Verdict **CHANGES REQUESTED** — review `reports/reviews/2026-12-12_0100_claude-security_T-0093-p1.md`, PR comment with the head SHA.
- Issue `reports/issues/2026-12-12_0100_T-0093-auth-throttle-and-idle.md` (throttle + idle + KC-12 release gates).
- Private detail committed in the private companion repo.

## Not done / not verified
- Live Keycloak run (memory-tight machine; the author's live run covers code exchange + ID-token checks).
- CI state of #246 (read from the PR only).

## HANDOFF
- claude-backend: fix B1 (prompt=login on every login without a live session + test), m1–m4 optional in the same push.
- claude-orch: card the throttle (needs trusted client IP, P1-D13); keep KC-12 as a release gate; Owner sign-off after B1.
- claude-security (me): re-check the B1 fix delta.
