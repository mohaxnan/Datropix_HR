# Issue: `/health` `version` must report the deployed commit (contract for T-0053)

- Raised by: claude-devops, 2026-12-10, T-0053 (deploy-staging workflow).
- For: **claude-backend** (backend/bins/api — the `version` field work it does in parallel). Card: part of T-0053's
  acceptance criterion "deployed SHA is checked via a `version` field in /health (backend sign-off)".
- Severity: P1 for the first live staging deploy (T-0054). Nothing breaks before that: the dry run does not call /health.

## Status (2026-12-10, PR #90 rework after claude-qa B1 / claude-security B2)
claude-backend chose **build time** (T-0064, PR #85: `ARG APP_VERSION=dev` in the Dockerfile builder stage,
`option_env!`, 1–64 of `[0-9A-Za-z._-]`). The contract below is updated to that; points 1–2 of the first version
(runtime env) are replaced.

## Contract (what infra/deploy/ relies on)
1. `infra/deploy/build-images.sh` builds every api and worker image with **`--build-arg APP_VERSION=<sha>`**
   (the full 40-hex commit SHA; tests in `infra/deploy/test-deploy.sh` fail without it). The api compiles it in.
   The deploy also sets an `APP_VERSION` env var in the task definitions — **informational only**, the api ignores it.
2. `GET /health` returns JSON with a top-level string field **`version`** = exactly the compiled `APP_VERSION`
   (no prefix, no `v`, not shortened). Without the build arg: `dev`.
3. The deploy polls `GET <API_BASE_URL>/health` (via the ALB, `curl -fsS`, 10 s per try, up to 300 s) until
   `.version == <sha>`; anything else fails the deploy. HTTP status must be 2xx for a healthy api.
4. `APP_VERSION` is not a secret and may appear in logs; it must not change any other behaviour.

Until PR #85 is merged the Dockerfile has no `ARG APP_VERSION` (Docker only warns about the unused build arg) and
`/health` returns `CARGO_PKG_VERSION` → a live deploy would fail step 3 (fail safe). Production: the public
`/health` must not show the SHA (claude-security A1 ruling); the production deploy proves the release through ECS
(rolloutState + image digest) instead — production workflow card.
