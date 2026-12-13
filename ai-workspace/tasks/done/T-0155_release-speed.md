# T-0155 — Faster demo: release build, prebuilt Windows bundle, api latency report

| Field | Value |
|-------|-------|
| Phase | Phase 1 — demo / UAT support |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE (claude-qa fast-lane APPROVE @ 631a0dc6, merged 47838781 via PR #391, 2026-12-13) |
| Priority | P1 (Owner: "I chose Rust and expected far more speed") |
| Depends on | #361 (T-0138 demo scripts, head 9517ef45) — this branch is stacked on it |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0155-release-speed · PR #372 (base fix/T-0132-demo-windows-run) |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

## Goal
The demo runs optimised code (release api/worker + built, compressed, cached web app) without the Owner's 8 GB
laptop ever compiling, and a repeatable CI report shows real per-endpoint latency, debug vs release.

Facts at the start (Owner's demo: debug api + Vite dev server, 8 GB machine, 404 requests): median 77 ms, p90 299 ms,
max 4.6 s. Slowest: letter PDF 1135 ms, EOS liability report 928, payslip PDF 868, today/alerts 640,
reports/leave 555, today/documents 528, me/summary 520, attendance/summary 415.

## Scope
- In: release profile; demo-up `--release` / `--prebuilt <dir>`; vite preview server config; CI workflow (Windows
  bundle artifact + bench); list of slow endpoints with causes for a backend follow-up.
- Out: fixing backend queries / PDF code (follow-up card for claude-backend); a failing latency budget (later).

## Files / areas locked
- backend/Cargo.toml (only the new `[profile.release]` table)
- scripts/demo-up.sh
- infra/docker/demo/vite-preview.config.mjs (new), infra/docker/demo/tests/static.test.mjs
- .github/workflows/perf.yml (new), .github/scripts/api-bench.mjs (new)
- ai-workspace/tasks/*/T-0155_*, ai-workspace/team/notebooks/claude-devops.md, ai-workspace/reports/daily/

## Decisions (made by claude-devops, Owner's speed rule: sensible defaults, recorded here)
1. **Release profile** (`backend/Cargo.toml`): `opt-level 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`,
   `debug = false`, `incremental = false`.
   - **thin, not fat LTO**: fat LTO links each of the 11 binaries single-threaded with several GB of RAM; in parallel
     that does not fit a 16 GB runner, and the api is database-bound (the gain over thin is a few percent).
   - **`panic = "unwind"` kept** (explicit): tower-http `CatchPanic` turns a handler panic into a 500 and the request's
     transaction rolls back. `abort` would let one bad request kill the process for every tenant.
   - **`overflow-checks = true`**: money is integer halalas; a wrapped i64 is a silently wrong salary, a checked one
     is a panic → 500 → rollback. Cost well under 1 %. `debug-assertions` stay off (release default).
   - The Dockerfile keeps `--config profile.release.strip=true` (same value; the file is pinned by repo-guards).
2. **Web server for the fast modes = `vite preview`** (already in the toolchain, already proxies `/v1` + `/health`, and
   Vite 8.4.1 compresses with brotli/gzip built in — checked in the Vite source, `@polka/compression`). Own config
   `infra/docker/demo/vite-preview.config.mjs` (no import of web/vite.config.ts, so no web-zone change): dist folder
   from `DEMO_WEB_DIST`, `Cache-Control: public, max-age=31536000, immutable` on hashed `/assets/*`, `no-cache` on
   index.html / SPA routes (ETag revalidation, so a new build shows at once). No hand-written server.
3. **demo-up.sh**: default unchanged (debug + dev server, for changing code). `--release` builds locally (strong
   machine only). `--prebuilt <dir>` = the unzipped CI artifact: no cargo needed, `bin/*.exe` + `web/`, and a WARNING
   when `BUILD-INFO.txt` names another commit than the checkout (migrations + seeds come from the bundle).
4. **CI** `.github/workflows/perf.yml` "release build + perf": manual (`workflow_dispatch`), every push to main that
   touches backend/web/demo files, and PRs that touch the perf files only. Not in ci-gate (report only, no budget).
   Pinned actions (same SHAs as ci.yml), `contents: read`, no `secrets.*`, artifacts 7 days (web-dist 1 day).
   - `windows-bundle`: windows-2025, release api/worker/migrate + every seed of demo-up.sh → `demo-bundle-windows-x64`.
   - `bench`: release AND debug api on the same seeded database (PostgreSQL 17.6 service, migrations, `seed.sql`,
     every `seed "…"` line of demo-up.sh — one seed list, no copy), sign-in by throwaway session rows (token hash
     only, like the real door writes), one HR letter issued through the real request → approvals → worker path,
     3 warm-up + 50 sequential calls per endpoint, median/p95 table in the job summary + JSON artifact. Release runs
     first, debug second (a warm database favours debug, so the speed-up shown is conservative).
5. Fixed on the way: `infra/docker/demo/tests/static.test.mjs` still expected `remember_pid`/`stop_pid` (renamed by
   #361 to `remember_proc`/`stop_proc`); the iac job did not run on #361, it would have failed on the next demo change.

## Acceptance criteria
- [x] Release profile set, reasons recorded (above).
- [x] `demo-up.sh --release` and `--prebuilt <dir>`; built web app served compressed with cache headers (CI check).
- [x] CI builds Windows x64 api/worker/migrate/seeds + web into a 7-day artifact; demo-up can use it.
- [x] CI bench: every main read endpoint ×50, median/p95 table in the job summary, report only.
- [x] Slow endpoints listed with cause for a backend follow-up (below); no backend query fixed here.

## Evidence
- Local: `node --test infra/docker/demo/tests/static.test.mjs` → 15/15 pass (4 new T-0155 tests + 2 fixed regexes).
- CI on ceec8bc7 (PR #372): ci.yml all green incl. ci-gate, rust, iac (static tests + `bash -n`), isolation.
- perf.yml re-run 49031009762 on 8186df4b (holidays `year` fix): bench green, **85/85 endpoints, 0 skipped**; sum of
  medians debug 1461 → release 746 ms. This runner was ~1.7× slower in absolute terms than the first run (e.g.
  payslip PDF debug 143 → release 13.8 ms, EOS liability 116 → 70 ms), but the debug/release ratios are the same, and
  the order of the slowest ten did not change. → Absolute CI numbers vary by runner; compare ratios within one run.
- perf.yml run 49028703379 — all 3 jobs green:
  - `web build` 16 s · `bench` release+debug build 732 s (cold cache), bench release 22 s, debug 50 s ·
    `windows-bundle` release build 1115 s (cold cache) → artifact `demo-bundle-windows-x64`, 60 MB, expires 2026-12-19.
  - Letter issued through request → approvals → worker in 2 rounds (`prepare`).
  - vite preview: `GET /` → `Cache-Control: no-cache`; `GET /assets/index-PpIBuH9N.js` →
    `Cache-Control: public, max-age=31536000, immutable`, `Content-Encoding: gzip`; `GET /health` proxied → 200.
  - 84 endpoints measured ×50 (1 skipped: `/v1/leave/holidays` needs `year` → fixed in the bench for the next run).
    Sum of medians: **debug 870 ms → release 400 ms**.

Slowest ten (CI, ubuntu 4 vCPU, PostgreSQL on the same runner, ms, median / p95):

| # | endpoint | debug | release | speed-up |
|---:|---|---:|---:|---:|
| 1 | employee: me/payslips/{run}/pdf | 104 / 110 | 9.4 / 9.9 | 11.0× |
| 2 | payroll/runs/{run}/payslips/{emp}/pdf | 94.4 / 100 | 9.2 / 9.8 | 10.3× |
| 3 | reports/eos-liability/xlsx | 78.5 / 82.6 | 33.6 / 40.7 | 2.3× |
| 4 | reports/eos-liability | 69.9 / 73.7 | 31.0 / 39.1 | 2.3× |
| 5 | reports/leave/xlsx | 52.7 / 64.6 | 27.1 / 33.4 | 1.9× |
| 6 | reports/leave | 41.8 / 56.9 | 24.1 / 32.7 | 1.7× |
| 7 | reports/attendance | 36.5 / 37.6 | 17.1 / 21.1 | 2.1× |
| 8 | time/attendance/summary | 32.9 / 43.5 | 21.3 / 29.0 | 1.5× |
| 9 | employee: me/summary | 19.0 / 20.6 | 10.9 / 12.3 | 1.7× |
| 10 | reports/payroll/xlsx | 16.1 / 17.2 | 5.5 / 6.0 | 2.9× |

Every other endpoint: debug 3.5–7 ms → release 2.4–4 ms.

**Main finding.** On CI even the DEBUG api answers in 4–100 ms. On the Owner's laptop the same endpoints took 400–1135 ms,
which is 10–150× slower. For example, letter PDF took 1135 ms there and 6.5 ms in CI debug, and today/alerts took
640 ms there and 3.9 ms here. So most of the demo's slowness comes from the machine, not the code. On the 8 GB laptop,
Docker/WSL, Keycloak, rustc and the Vite dev server compete for memory, and the dev server compiles modules on demand.
The release bundle helps in two ways: it ends local compiling (rustc no longer needs ~GBs), and it serves a pre-built,
compressed web app. On top of that, the code itself gets 1.3–11× faster. The real demo numbers after the switch must be
measured on the laptop (Owner/QA run `demo-up.sh --prebuilt`).

## Slow endpoints and causes (backend follow-up for claude-backend, NOT fixed here)
Sources: the CI table above plus a code reading with file:line evidence (summarised; round trips are counts from the
code, not measurements).
1. **Fixed cost on every request: about 15 DB round trips and 3 transactions.** The session middleware runs
   `resolve_and_touch` (BEGIN, set_config, resolve, touch with `SELECT … FOR UPDATE`, COMMIT) and then `membership_id`
   in a second transaction (`crates/identity/src/store.rs:323-373`). The handler opens its own transaction plus
   `RESET ALL` on release (`crates/db/src/database.rs:99`), and grants are read through a 4-table join on every check
   with no per-request cache (`crates/access/src/check.rs:48-64`). This is the ~2.5 ms floor of every release call.
   → Resolve session + membership in one definer function, and cache grants per request.
2. **Payslip PDF (both routes, #1/#2): Typst renders on every request.** The stdlib is rebuilt per call and
   `comemo::evict(0)` runs after each render (`crates/documents/src/lib.rs:135,148`); the DB transaction stays open
   during the render (`crates/payroll/src/payslip_pdf.rs:273`). Fonts are already cached. → Cache the library,
   evict with a max age, render after commit (or store the PDF at lock time, as letters do).
3. **EOS liability (#3/#4): N+1.** `crates/eos/src/reporting.rs:78-84` calls `leave::payroll::annual_available_x100`
   once per employee, and each call runs about 8 queries (≈320 round trips for 40 employees). `ensure_setup` also
   writes `INSERT … ON CONFLICT` on a GET (`crates/eos/src/lib.rs:115-127`). → A set-based `annual_available_for(ids[])`.
4. **Leave report (#5/#6): N+1.** `crates/leave/src/reporting.rs:39-43` calls `balance_of` per employee × type
   (about 7 queries per employee; settings reloaded each time, `crates/leave/src/balances.rs:195-272`). → The same
   batched balance query as #3.
5. **Attendance summary / report (#7/#8): N+1.** `subject_of_employee` (3 queries) runs per employee
   (`crates/attendance/src/report.rs:262-266`), and again in the scope filter without a company-wide grant
   (`:149-154`). → One recursive query for all ids, or reuse `people::insights::scope_of`.
6. **me/summary (#9): 8 sequential transactions**, each with its own grants + subject lookup
   (`crates/selfservice/src/lib.rs:168-305`). → One shared transaction with grants loaded once, or `tokio::join`.
7. **today/alerts:** `ensure_schedule` writes on every read (`crates/today/src/lib.rs:76-84`) → move it to startup/the job.
   No N+1. Letter PDF serves the stored PDF (no render) but checks grants 3× (`crates/letters/src/lib.rs:242-251`).
- No missing index found that matters at 40 employees; field decryption is not on these paths.
- Optional for developers who still run debug: `[profile.dev.package."*"] opt-level = 2` would make Typst and other
  dependencies fast in debug builds too. Not set here because it changes the rust job's compile time and cache; it is
  a decision for the follow-up.

## Log
- 2026-12-13 claude-devops: card created + claimed (orch brief); branch stacked on #361 head 9517ef45; PR #372.
- 2026-12-13 claude-devops: CI green (ci.yml + perf.yml run 49028703379), evidence + causes filled, holidays `year`
  added to the bench, card → review. Not done: a real `--prebuilt` run on the Owner's laptop (demo running; no Docker
  for me) — QA/Owner step.
