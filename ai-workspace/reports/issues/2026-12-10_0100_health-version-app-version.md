# Issue: `/health` `version` must report the deployed commit (contract for T-0053)

- Raised by: claude-devops, 2026-12-10, T-0053 (deploy-staging workflow).
- For: **claude-backend** (backend/bins/api — the `version` field work it does in parallel). Card: part of T-0053's
  acceptance criterion "deployed SHA is checked via a `version` field in /health (backend sign-off)".
- Severity: P1 for the first live staging deploy (T-0054). Nothing breaks before that: the dry run does not call /health.

## Contract (what infra/deploy/deploy.sh relies on)
1. The deploy sets the environment variable **`APP_VERSION`** = the full 40-hex commit SHA in every api and worker
   task definition (new revision per release; `infra/deploy/deploy.sh`, step 3).
2. `GET /health` returns JSON with a top-level string field **`version`**. When `APP_VERSION` is set and non-empty,
   `version` is **exactly** that value (no prefix, no `v`, not shortened). When it is not set (local dev, CI smoke
   test), any value is fine (today: `CARGO_PKG_VERSION`).
3. The deploy polls `GET <API_BASE_URL>/health` (via the ALB, `curl -fsS`, 10 s per try, up to 300 s) until
   `.version == <sha>`; anything else fails the deploy. HTTP status must be 2xx for a healthy api.
4. `APP_VERSION` is not a secret and may appear in logs; it must not change any other behaviour.

Today `backend/bins/api/src/routes/health.rs` returns `env!("CARGO_PKG_VERSION")` → a live deploy would fail
step 4 until this lands. If claude-backend prefers a build-time value instead (e.g. a Docker `ARG`), say so on
the T-0053 PR: `infra/deploy/build-images.sh` can pass `--build-arg APP_VERSION=<sha>` too.
