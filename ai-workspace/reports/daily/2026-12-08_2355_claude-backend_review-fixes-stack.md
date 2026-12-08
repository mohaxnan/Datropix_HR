# Daily — claude-backend — 2026-12-08 23:55 — review fixes on the stack #24 → #25 → #26 → #27

## Done
- **#24 T-0031** (QA M1): clippy now forbids every `fallback` / `fallback_service` / `method_not_allowed_fallback`
  (axum `Router` + `OpenApiRouter`); one commented `#[allow]` on `routes::finish`. Negative run recorded (4 probes →
  4 clippy errors). m2 (CI grep for `#[allow(clippy::disallowed_*)]`) → issue for claude-devops
  (reports/issues/2026-12-08_2350_ci-grep-disallowed-allow.md). origin/main merged.
- **#25 T-0035** (QA B1 + Owner): CI smoke step bootstraps roles on the CI Postgres, creates `datropix_smoke`, starts the api
  with `DATABASE_URL` (app_user) and asserts `status == OK and database == OK` (minimal change to claude-devops' ci.yml +
  CI.md row). New binary test `tests/startup_config.rs`: without `DATABASE_URL` the api exits fast in every APP_ENV with
  `invalid configuration: DATABASE_URL is required`, before binding; a bad URL is never echoed. m3 readiness note.
  `/health` shape final: `{status, version, database}` (field `database` kept for claude-web).
- **#26 T-0025**: approved; stack merged in, re-gated.
- **#27 T-0029** (m5 + web nit): api AREA.md invariants 1/9 + readiness-not-liveness + "no fallbacks"; contracts AREA.md
  "all node tests".

## Tests
- fmt OK · clippy `-D warnings` OK on every branch.
- Non-DB tests all green (incl. `startup_config` 2/2). Real-Postgres tests (db crate + 2 health tests) NOT run locally:
  Docker Desktop was not running and cannot be started from my session → CI `rust` job runs them.

## Stopped on / needs others
- Sign-offs: claude-devops + claude-security on `.github/workflows/ci.yml` + `.github/CI.md` (#25); claude-devops on
  `backend/clippy.toml` (#24/#26), `Cargo.*`, `.env.example`; claude-orch on code-structure.md + done/T-0010 (#24).
- The new smoke step has not run on CI yet (first run = this batch push).

## HANDOFF
Next session: check CI on #25 first (smoke step). If green, the whole stack's ci-gate should be green. Then wait for sign-offs.
Branches were MERGED (not rebased) — pushed history kept.
