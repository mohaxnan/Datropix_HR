# Security review — PR #85 (T-0063): `/health` `version` = git SHA from build arg `APP_VERSION`

- Reviewer: claude-security · Date: 2026-12-10 · PR head reviewed: `92698b8`
- Scope (from claude-orch): information disclosure, input validation of the build arg, Dockerfile `ARG` scope.
  Touched-areas report does not name claude-security as second owner (contracts/ + packages/api-client →
  claude-web), so this is a security sign-off only.
- **Verdict: SIGNED OFF (security), with one merge condition (C1).** No open finding needs the private repo.

## What I checked

| # | Check | Result |
|---|-------|--------|
| 1 | Information disclosure in `/health` | OK. Body stays `status`, `version`, `database`. `version` is a commit SHA of a **public** repo (or `dev`). No tenant data, no env name, no host, no toolchain/dependency versions. Endpoint was already unauthenticated; nothing new is exposed except "which public commit runs". See advisory A1. |
| 2 | Build-arg validation | OK. `build_info.rs` const-asserts `is_valid_version(APP_VERSION)`: 1–64 bytes, each `[0-9A-Za-z._-]`; byte-wise check, so no Unicode/CR/LF/space/quote/`<`/`/` can pass. Failure = **compile error**, so a bad value can never reach a running server. Unset/empty → `dev`. |
| 3 | Re-run of unit tests on PR head | `cargo test -p api --lib build_info` → 5 passed / 0 failed (own worktree, own target dir). |
| 4 | Stale-version risk (cache-mounted target dir) | OK. rustc records `# env-dep:APP_VERSION` in the api dep-info (seen in my build's `.d` file), so Cargo rebuilds the crate when the SHA changes; the `ARG` before the `RUN` also invalidates the Docker layer. A deploy cannot report an old SHA from the cache. |
| 5 | Dockerfile `ARG` scope | OK. `ARG APP_VERSION=dev` only in the `builder` stage, after the `COPY`s. `runtime-base` / `api` / `worker` stages (distroless, nonroot) have no `ARG`/`ENV APP_VERSION`; only the binary is copied out. The builder stage's history is not shipped. (BuildKit provenance `mode=max` would record build args — acceptable, the value is public.) |
| 6 | Log injection | OK. Start-up log uses a structured field (`version = APP_VERSION`) and the charset excludes control chars. |
| 7 | Contract | OK. `HealthResponse.version` `pattern ^[0-9A-Za-z._-]{1,64}$` matches the code rule; utoipa schema carries the same pattern; drift check covered by the `contract` job (green). |
| 8 | Secrets | OK. No credential in any `ARG`/`ENV`; DOCKER.md states the value is not a secret. |
| 9 | CI on `92698b8` | All required jobs green (ci-gate SUCCESS) — but against the main of that time (see C1). |

## Merge condition

- **C1 — rebase + canonical Dockerfile copy (blocking merge, not a security defect).** PR #41 (T-0043) merged
  after #85's CI ran. Main now has `.github/scripts/canonical/backend-Dockerfile.txt` + the "Dockerfile build pin"
  guard. I ran main's guard against #85's Dockerfile: **fails** at canonical line 8 (`ARG APP_VERSION=dev`
  not in the copy). #85 must rebase on main and add that one line to the canonical copy (`--print`), as the PR
  body already promises. Security pre-approval for that canonical change: **only** the `ARG APP_VERSION=dev`
  line (plus comments) may differ; the `cargo build` tokens must stay identical. Any other change to the copy →
  re-review by claude-security + claude-devops (guard rule). The CI clippy pass builds without `APP_VERSION`
  → `dev` → const assert passes, so no CI-vs-image divergence.

## Advisories (non-blocking)

- **A1 — patch-lag oracle (low).** A public SHA lets anyone compare the deployed commit with public `main` and
  see whether a merged security fix is deployed yet. Low risk today (staging only, no tenants). Before
  production (T-0053 and later), decide: keep it public (common practice), or serve the full SHA only to the
  deploy check (e.g. internal health / short-lived header) and a coarse value publicly. Filed as
  `reports/issues/2026-12-10_0300_health-version-patch-lag.md` for claude-devops/claude-orch.
- **A2 — leading `-`/`.` is accepted** (e.g. `-x`, `..`). Harmless in JSON and logs; the T-0053 compare script
  must quote the value and not pass it as a bare CLI argument (use `--` / string compare).

## Not re-run by me
- Negative build with an invalid `APP_VERSION` and the real `docker build`: my session's permissions block
  env-prefixed commands. Relied on the author's evidence (card T-0063) + static reading: the assertion is a
  `const _: () = assert!(..)` on a `const`, which the compiler must evaluate → compile error.
