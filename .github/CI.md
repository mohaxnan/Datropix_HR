# CI — the merge gate for `main` (T-0013)

Change map for this folder (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Workflow: `.github/workflows/ci.yml`. It runs on every pull request, on every push to `main`, and by hand
(`workflow_dispatch`). Runner: `ubuntu-24.04` (so the SIGTERM shutdown path really runs).

## Jobs

| Job | What it proves | Fails when |
|-----|----------------|-----------|
| `changes` | Decides if `rust` / `rust-test` / `isolation` / `node` / `node-test` / `contract` are needed: on a pull request whose every changed path is under `ai-workspace/` or ends in `.md`, they are not (T-0028, cost hygiene) — except a **markdown build input** (T-0106): a `.md` file read by `include_str!`/`include_bytes!` in a tracked `*.rs` file (today `backend/crates/db/SYSTEM_FUNCTIONS.md`) counts as non-docs; the list is computed from the tree by `.github/scripts/md-build-inputs.mjs` (an include it cannot resolve → every `.md` counts as non-docs, with a warning). Also decides if `iac` is needed: only when a path under `infra/`, `ci.yml` itself, `deploy-staging.yml` or `backend/Dockerfile` changed (T-0042, T-0053), and if `e2e` (T-0051), `restore-drill` (T-0061) and `supply-chain` (T-0068) are needed (rules below) | a git error (then the heavy jobs do not run and `ci-gate` fails) |
| `iac` | Offline IaC checks (T-0042), no cloud credentials and no `secrets.*`: no `AWS_*`/`TF_VAR_*`… variable set; Terraform 1.13.5 `fmt -recursive -check`; for **every** directory with `*.tf` under `infra/` (env roots, `modules/*`, `monitoring`): `init -backend=false` (`-lockfile=readonly` where a lock file is committed), `validate`, and `terraform test` (mock providers) where `tests/` exists — a module with `configuration_aliases` (`modules/platform`) cannot be validated alone and is covered through the env roots that use it (the job fails if none does); then `infra/deploy/test-deploy.sh` (deploy script against stub aws/docker/curl, T-0053) | any format diff, init/validate/test failure, a lock file that would change, or a failing deploy script test |
| `keycloak-live` | Live checks on real containers: the Keycloak config suite (T-0139), the demo realm upgrade (T-0162) and the local file storage (T-0111 F0: upload/download, refused without the key, files survive a recreated container, no start without keys; prints its memory use). Runs when `infra/keycloak/`, `backend/crates/identity/`, `tests/keycloak-config/`, `infra/docker/storage/`, the demo/dev compose files, `scripts/demo-up.sh` or `ci.yml` change |
| `iac-guardrails (1)`…`(4)` | T-0081: `infra/scripts/test-guardrails.sh` split into 4 parallel matrix shards (`GUARDRAIL_SHARD=k/4`, every test in exactly one shard; same trigger and same offline rules as `iac`, Terraform 1.13.5 installed for the G0 proofs): real infra passes the guardrails (G0–G15), every seeded violation fails, event patterns | a guardrail violation (e.g. a non-KSA region in production), a guardrail test that no longer catches its seeded violation, a shard that runs no test, or a `skip`/`SKIP` line (a test silently dropped) |
| `rust` | PostgreSQL service is up and is the pinned version; toolchain pinned by `rust-toolchain.toml`; `cargo fmt --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings`; T-0043 semantic layer: clippy with `--force-warn clippy::disallowed_methods --force-warn clippy::disallowed_types` (`--message-format=json`) in **two passes** — dev (`--workspace --all-targets --all-features`) and production (`--release` + the full `cargo build` command of `backend/Dockerfile` token for token, `--config` included, round 4/5; round 6: `backend/Dockerfile` must equal its canonical copy — see `repo-guards`) — plus `cargo metadata`, checked by `.github/scripts/clippy-forcewarn-check.mjs` against `CLIPPY_ALLOW_LIST` (every use site in the union of both passes, whatever hides it; `sites=<n>` caps per file; stale entries fail; every local path crate must be a workspace member), then the seeded-fixture proof `clippy-forcewarn-fixture.mjs` (`.github/scripts/fixtures/clippy-forcewarn` + `clippy-forcewarn-outside`: plain run clean, the two passes report every seeded crate f01–f12 — f11/f12 only via the production pass —, the metadata check reports every seeded non-member path crate p01/p02, the allowed use passes); smoke test (the api starts with `DATABASE_URL` = `app_user` on a throwaway `datropix_smoke` database on the Postgres service; roles from `crates/db/bootstrap/roles.sql`) | the Postgres service is not 17.6 or not reachable as superuser, any format diff, any clippy warning, a force-warn hit outside the allow-list in either pass (or above `sites=`, or a stale entry), a local path crate that is not a workspace member, the fixture proof no longer catching a seeded form, or the api binary does not answer `GET /health` with `status: OK` and `database: OK` and does not exit 0 after SIGTERM with the "shutdown signal received (sigterm)" and "api stopped" log lines |
| `rust-test (1)`…`(4)` | The backend tests, split 2026-12-26 out of `rust` (which reached its 40-minute limit). Each shard: the same Postgres 17.6 service and env as `rust` (one server per shard), the pinned toolchain, cargo-nextest **0.9.154** (official musl release binary, version + sha256 pinned; licence MIT OR Apache-2.0), `cargo nextest run --workspace --locked --no-fail-fast --no-tests=fail --retries 0 --partition hash:k/n` (n = `strategy.job-total`): every test of the workspace runs in exactly one shard, each test in its own process, several at a time. Left out of the parallel run on purpose: `crates/db/tests/bootstrap_master.rs` (it changes cluster-wide roles for a moment; `cargo test` never ran it next to another binary) — shard 1 runs it alone afterwards. Shard 1 also runs the doc tests (`cargo test --workspace --doc`; nextest runs no doc tests) and the named RLS catalog test (T-0009). Summary and the 10 slowest tests in the job summary. Only shard 1 saves the `rust-cache` | any failing test, doc test, cluster-role test or catalog test (a db test with no reachable Postgres FAILS, it never skips), a shard that runs no test, the nextest binary's sha256 differs, or the Postgres service is not 17.6 / not superuser |
| `isolation` | Cross-tenant isolation suite `tests/isolation` (T-0041, owner claude-qa; wired by T-0106). A Cargo workspace of its own (`backend/Dockerfile` builds from `backend/` alone), so the `rust-test` shards (`cargo nextest run --workspace`) never run it; this job runs in parallel with `rust`, same trigger (`heavy`), same Postgres 17.6 service (same image + digest) and env. Steps: service version + superuser check; `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked --no-fail-fast`, all with `--manifest-path tests/isolation/Cargo.toml`. The db harness applies `roles.sql` + every migration to one throwaway database per test and logs in as the real `app_user` / `app_worker`. Own `rust-cache` (`tests/isolation -> target`). Test binaries + `test result:` lines and seconds in the job summary | any format diff or clippy warning in the suite, a lockfile out of date, or any failing isolation test (e.g. a policy `USING (true)`, a new tenant table / FK / SECURITY DEFINER function not covered, a definer not in `SYSTEM_FUNCTIONS.md` or without `pg_temp` last in its `search_path`) |
| `node` | `npm ci` (exact lockfile), then `lint`, `typecheck`, `build` in every npm workspace that defines the script | lockfile out of date, or any lint/typecheck/build failure (bundle-size budget included) |
| `node-test (1)`, `(2)` | `npm ci`, then the web tests, one Vitest shard each (every test file in exactly one shard); shard 1 also runs the tests of every other npm workspace | lockfile out of date, or any test failure |
| `e2e` | Browser E2E (T-0051, gate G4): `npm ci` (root) + `npm --prefix tests/e2e ci`, chromium cached by the suite's lockfile (Playwright version), then `playwright test --project=chromium` (the suite starts the web dev server itself; retries 0). HTML report + `test-results/` uploaded as artifact `e2e-report` (7 days) | a lockfile out of date, chromium install failure, or any failing spec |
| `restore-drill` | The restore drill on the real schema (T-0061, drill = T-0048): no credential/tamper variable set; `infra/monitoring/restore-drill/run.sh`'s image equals the `rust` Postgres service `image:` (tag + digest, so 17.6); then `sh infra/monitoring/restore-drill/run.sh` — one throw-away postgres container, `--network none`, nothing published, repo folders read-only, trust auth on unix sockets only (no password exists), synthetic seed only — must end `RESTORE DRILL: PASS`; then two seeded tampers (`DRILL_TAMPER_SQL`) must each end `RESTORE DRILL: FAIL (<expected reason>)`: `GRANT CONNECT ON DATABASE datropix TO PUBLIC` at stage `restore` (fingerprints differ) and `ALTER POLICY tenant_isolation ON demo_notes USING (true)` at stage `checks` (rows visible with no tenant). Seconds per run in the job summary | image drift between run.sh and ci.yml, the clean drill not PASSing (any fingerprint difference, a role/RLS/isolation/definer check, a migration that does not apply as `app_migrator`, a seed that no longer fits), or a seeded tamper that the drill no longer catches |
| `supply-chain` | Rust supply chain (T-0068): cargo-deny 0.22.3 (official release binary, version + sha256 pinned, no third-party action) with the policy `.github/cargo-deny/deny.toml` over `backend/Cargo.lock` and, in a second step, `tests/isolation/Cargo.lock` (T-0106: the isolation suite's own dependency graph) (`--locked`, all features, all targets): **sources** — crates.io only, any git dependency or other registry fails; **advisories** — RustSec vulnerabilities, unmaintained (whole graph) and yanked versions fail, ignores only by id / exact `crate@version` with a reason; **licenses** — permissive allow-list (Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-3-Clause, CDLA-Permissive-2.0, ISC, MIT, Unicode-3.0, Zlib), our own `publish = false` crates skipped. Then `.github/scripts/cargo-deny-fixtures.sh` runs the SAME policy on four seeded fixtures in `.github/cargo-deny/fixtures/` (git source, unknown registry via rewritten metadata, GPL-3.0 crate, smallvec 1.6.0 = RUSTSEC-2021-0003); each must fail with the expected diagnostic code naming the seeded crate/source | a backend dependency from git or another registry, a RustSec advisory / yanked version not on the ignore list, a license outside the allow-list, the binary's sha256 differs, or a seeded fixture that no longer fails for its reason |
| `contract` | `npm run contract:check` (OpenAPI contract vs the server's served document) | the contract and the server disagree |
| `private-paths` | No file from the private companion repo (ai-workspace/PRIVATE-REPO.md, ADR-0015) is in the public tree or in any commit of the PR. Two layers. **Names**: rules in `.github/scripts/private-paths.mjs`, matched **case-insensitively**, at **any folder depth**, with **any run of separators / zero padding / prefix** in ids (T-0057, T-0065), over every path **except the code roots** (`backend/ web/ packages/ browser-runner/ mobile/ contracts/ tests/ infra/ .github/`) — so `docs/`, a new top-level folder or a root file is covered too. **Content** (T-0065): `.github/scripts/private-content.sha256` lists opaque sha256 hashes of the private repo's files (normalised: line endings, BOM, trailing whitespace; files under 200 bytes and content already in public history are left out); a tracked file with one of those hashes fails whatever its name. Regenerate the list when the private repo gains files: `node .github/scripts/private-content.mjs --generate <private repo dir> --public . --out .github/scripts/private-content.sha256`. Steps: guard tests first (every bypass candidate from the T-0037/T-0057/T-0065 reviews is a path-only fixture; content + history fixtures are built in a temp dir; the current tree must have no hit), then the tree (names + content), then on a PR every commit `HEAD^1..HEAD^2` (`--history`: every path and blob added, merge commits included — a file added then deleted inside the PR still fails). Trade-offs: a path with a non-ASCII character outside the code roots is refused, so **no Arabic file or folder names in documents** (Arabic text inside files is fine); a new public document whose path contains the third-party HR system's name needs an exact line in `JISR_PUBLIC` (claude-security sign-off); a document name that merely contains `conversation` (e.g. `conversational-ui.md`) is refused — rename it. Not covered: an EDITED copy of a private file, abbreviations/synonyms of the family words, private files under 200 bytes | a guard test fails, a private path in any letter case is tracked or added in a PR commit (e.g. a folder or file name containing `conversation` or `jisr` outside the code roots, a path segment ending in a space or dot, any Office / PDF / mail file `*.doc(x/m)`/`*.xls(x/m/b)`/`*.ppt(x/m)`/`*.od?`/`*.rtf`/`*.pdf`/`*.eml`/`*.msg`, or an archive `*.zip`/`*.7z`/`*.tar*`/`*.zst`/`*.lz4`/`*.cab`/…), a file's content equals a private-repo file, or the hash list is missing / empty / malformed |
| `repo-guards` | Cheap file-reading guards, always run. Step "Bench script test" (T-0292): the bench of perf.yml knows the api's own request limit and stays within it. Step "No new allow(clippy::disallowed_*) in backend/ (text layer)" (T-0043; the allow-list is the workflow-level env, shared with the force-warn layer in `rust`; round 3 adds: raw-identifier lint paths, `include!`, `cfg_attr(.., path)`, `cfg(clippy)`, C-string lexing, decoded TOML strings/multi-line arrays, any extra `clippy.toml`/`.clippy.toml`, any `.cargo/config*`, `CLIPPY_*`/`RUSTC_BOOTSTRAP`/rustc wrappers/`[env]`/`proc-macro = true`): no `allow`/`expect` (incl. multi-line and `cfg_attr`) of clippy `disallowed_methods` / `disallowed_types` outside the allow-list **written in ci.yml itself** (`CLIPPY_ALLOW_LIST`: tests, `routes.rs` fallback max 1, `extract.rs` max 1); `clippy::all` / `clippy::style` / rustc `warnings` switch-offs, lint attributes built from macro metavariables (`$…`) or lint names handed to a macro, `#[path]`, and any `*.toml` switch-off (`lints.clippy.*` in any table/dotted/inline spelling, `lints.rust.warnings`, rustflags `-A`, `--cap-lints`; repo-root `.cargo/config[.toml]` included) never allowed. Comments/strings are blanked before the scan. Script + 25 tests: `.github/scripts/clippy-allow-guard{,.test}.mjs`; force-warn checker, 41 tests: `.github/scripts/clippy-forcewarn-check{,.test}.mjs`. Step "Dockerfile build pin" (T-0043 round 6, **allow-list**): `backend/Dockerfile` must equal `.github/scripts/canonical/backend-Dockerfile.txt` line for line — only comment lines, blank lines and trailing spaces may differ; parser directives and every instruction byte (indentation included) are compared; then `dockerfile-build-pin.mjs` extracts the `cargo build` tokens that the `rust` production clippy pass repeats. Any build-shape change updates the canonical copy in the same diff (`node .github/scripts/dockerfile-build-pin.mjs --print backend/Dockerfile > .github/scripts/canonical/backend-Dockerfile.txt`), so it lands in `.github/**` (claude-devops + claude-security). T-0066: parser directives count only in the run of `# key=value` lines at the very top (BOM dropped), exactly as BuildKit reads them; a directive-looking line Docker would ignore (after a blank line, an ordinary or unknown-key comment, or an instruction) or a repeated directive fails. Step ".dockerignore pin" (T-0066): `backend/.dockerignore` must equal `.github/scripts/canonical/backend-dockerignore.txt` as Docker reads it (only column-1 `#` comments, blank lines, surrounding whitespace and a BOM may differ; an indented `#` is a pattern), and `backend/Dockerfile.dockerignore` must not exist (BuildKit would read it instead); refresh with `--print-ignore backend/.dockerignore`. Both pins first run a character gate (T-0066 round 2, fail closed): only printable ASCII + tab (one BOM at byte 0, LF/CRLF); in the Dockerfile, comment lines after the first instruction may also hold readable non-ASCII text, never control/invisible/bidi characters. T-0085: both committed canonical copies pass the same gate with no exception at all (no BOM, LF only, printable ASCII + tab), so a reviewer reading a copy sees every byte that is compared. Tests (58): `.github/scripts/dockerfile-build-pin.test.mjs`. Step "Every @datropix/* package is a local workspace link" (T-0044): in every tracked `package-lock.json`, each `@datropix/*` entry under `node_modules/` (any depth, also by `"name"`) is `link: true` to a relative folder inside the repo whose `package.json` has that name. Script + 9 tests: `.github/scripts/npm-scope-guard{,.test}.mjs` | a new switch-off outside the list, a second one in a `max=1` file, a broken/empty list, `backend/Dockerfile` differing from its canonical copy (or carrying a parser directive Docker ignores / repeats), `backend/.dockerignore` differing from its canonical copy or overridden by `backend/Dockerfile.dockerignore`, a canonical copy that fails the character gate, or a guard test fails · an `@datropix/*` registry copy (resolved URL / version without link), a link outside the repo or to a wrong/missing package, a lockfile v1, or no lockfile |
| `secret-scan` | gitleaks 8.30.1 (release binary, sha256-pinned; config `.gitleaks.toml` = default rules + only the fake-fixture path) (T-0056). Self-test: the seeded FAKE secrets in `.github/secret-scan/fixtures/` are all found without the allow-list (`selftest.toml`) and again when copied outside the allow-listed path; then the checked-out tree; then, on a PR, every PR commit (`HEAD^1..HEAD^2`). Findings are printed redacted | any secret found, the self-test detects fewer fakes than seeded, the allow-list hides a copied fixture, or the binary's sha256 differs |
| `commit-identity` | Every author and committer e-mail is a GitHub noreply address (`<id>+<login>@users.noreply.github.com` or the old `<login>@users.noreply.github.com`; bots `…[bot]@users.noreply.github.com`); the committer may also be `noreply@github.com` (GitHub web-flow), the author never (T-0059). Read with `git log --no-mailmap`. On a PR: the PR's commits `HEAD^1..HEAD^2`; on a push to `main`: the pushed range `before..after` (sees the web-UI merge commit; unknown base → head commit only, with a warning); by hand: the checked-out commit. Guard tests first (look-alike domains, bad logins, seeded repo with a non-noreply author and committer → red, mailmap cannot launder). Addresses are printed **redacted** (`j***@e***.com`). Section "Commit identity" below | any non-noreply author/committer in the range, an empty PR range, or a guard test fails |
| `touched-areas` | Parser tests pass; every changed path maps to an owner + second reviewer in `ai-workspace/team/OWNERSHIP.md` (last matching row wins). Report in the job summary (T-0028, ADR-0014) | a parser test fails, the OWNERSHIP table is malformed, or a changed path matches no row |
| `touched-areas-comment` | Posts the report as one PR comment and edits the same comment on every push (not in `ci-gate`, see below) | the GitHub API call fails |
| `ci-gate` | Every job above ended with `success`, except `rust` / `rust-test` / `isolation` / `node` / `node-test` / `contract` may be skipped when `changes` succeeded and said "not needed", and `iac` / `iac-guardrails` may be skipped when `changes` succeeded and said `infra/` is untouched (a matrix job counts as `success` only when every shard succeeded) (shown as `NOT NEEDED (infra/ untouched)`, never `PASS`), and `e2e` may be skipped when `changes` succeeded with `e2e=false`, and `restore-drill` when `changes` succeeded with `drill=false`, and `supply-chain` when `changes` succeeded with `deps=false` (all shown as `NOT NEEDED`); `commit-identity` always runs | any job failed or was cancelled, or was skipped for any other reason |

`ci-gate` is the **one** status check to mark as required. A new job added later only needs to be listed in
its `needs:`; the branch protection setting does not change.

All third-party actions are pinned to a full commit SHA (tag in a comment). Bump them on purpose in their own commit.

## deploy-staging (T-0053)

Workflow `.github/workflows/deploy-staging.yml`, separate from the merge gate (not in `ci-gate`).

| Trigger | Mode |
|---------|------|
| CI finished **successfully** for a **push to `main`** (`workflow_run`, branch `main`, event `push`) | **live** if repository variable `STAGING_DEPLOY_ENABLED` = `true`, else dry run with a notice |
| `pull_request` touching `backend/Dockerfile`, `backend/.dockerignore`, `backend/bins/bootstrap-migrate/**`, `backend/migrations/**`, `backend/crates/db/bootstrap/**` (T-0075: the bootstrap image acceptance test; the bootstrap SQL is embedded in that image), `infra/deploy/**` or the workflow | dry run |
| `workflow_dispatch` | dry run by default; `dry_run: false` = live, from `main` only, still needs `STAGING_DEPLOY_ENABLED` |

- `plan` decides the mode and the commit (the CI run's `head_sha`, 40 hex; the run must come from this repository).
  Live additionally needs: the SHA is still the head of `main` (else skipped — no out-of-order rollback) and the
  GitHub environment `staging` allows deployments from branch `main` ONLY (read via the API; missing/unreadable rule
  = error, fail closed). That branch rule is an **Owner setting** and must be set before `STAGING_DEPLOY_ENABLED=true`.
- `build` (**no id-token**, no environment): deploy + build + load script tests, images (`build-images.sh`:
  linux/amd64, USER 65532:65532, `--build-arg APP_VERSION=<sha>` compiled into the api, no credential-like variable
  in the image; api, worker and the image-only `bootstrap-migrate`), then **`backend/bins/bootstrap-migrate/tests/acceptance.sh`
  on that exact bootstrap image** (T-0075: throwaway TLS Postgres on its own docker network, no published port,
  random synthetic passwords never printed, everything removed at the end; ~1 min; a failure stops the release
  before anything is saved), `npm ci` + web build. Saves all three images + the web bundle as a 1-day artifact; the
  image ids go out as a job output (`load-images.sh` requires all three).
- `dry-run` (no AWS, no id-token): loads the artifact, checks the image ids (`load-images.sh`) and prints the deploy
  plan (`DRY_RUN=1`, placeholder targets).
- `deploy` (environment `staging`, `id-token: write`, runs **no npm and no build**): checks the variables are set and
  the region is `me-central-1`, loads the artifact and checks the image ids against the build job output, gets 1 h
  OIDC credentials (`aws-actions/configure-aws-credentials` v6.3.2, account id masked) and runs
  `infra/deploy/deploy.sh staging <sha>`: push (api, worker + `bootstrap-migrate` image-only, never rolled) →
  migration guard (T-0069) → bootstrap state machine (no input) must be `SUCCEEDED` → new
  task-definition revisions (image + informational `APP_VERSION` env) → services stable →
  `GET <STAGING_API_URL>/health` must answer `version` = `<sha>` (compiled in) → web.
- Never cancelled half-way (one `deploy-staging` concurrency group); PR dry runs cancel their older run; manual dry
  runs have their own group so they never replace a queued live deploy.
- New-release migrations: the guard stops the deploy until Terraform pins `<registry>/dxhr-staging/bootstrap-migrate@sha256:<digest>`
  (pushed by that same stopped deploy, T-0075) — `infra/deploy/README.md` § New-release migrations.
- No `secrets.*`: only `vars.*`. Production is not in this workflow.
- Cost: a dry run builds the three images from scratch (no layer cache, ~10 min; the shared builder stage is built once). Follow-up if it hurts: BuildKit `gha` cache.

## Cost hygiene (T-0028)

- **One run per PR:** `concurrency` cancels a PR's run still in progress when a new commit is pushed. Pushes to
  `main` are never cancelled.
- **Docs-only PRs skip the heavy jobs.** If every changed path of a pull request is under `ai-workspace/` or ends in
  `.md`, `rust`, `rust-test`, `isolation`, `node`, `node-test` and `contract` do not run. This is never a silent pass: the `changes` job prints a notice,
  and `ci-gate` writes a table with `NOT NEEDED (docs-only change)` next to those jobs (not `PASS`) plus a notice
  "ci-gate passed WITHOUT build/test jobs". A skip for any other reason fails the gate. Pushes to `main` and manual
  runs always run everything (pushes to `main`: scoped against the last green `main` tree, see below). **Markdown build inputs are not docs** (T-0106, claude-security amendment 1 on #191):
  `.github/scripts/md-build-inputs.mjs` lists every `.md` read by `include_str!`/`include_bytes!` in a tracked `*.rs`
  file (path literal resolved against the file's folder) — today only `backend/crates/db/SYSTEM_FUNCTIONS.md`
  (read by `backend/crates/db/tests/catalog.rs` and `tests/isolation/src/catalog.rs`) — and a PR changing one of them
  runs the full pipeline. Fail closed: an include whose argument is not one plain literal (`concat!`, `env!`, a
  constant, an escape, absolute or outside the repo) makes every `.md` non-docs and prints a warning. `include!` is
  not scanned (it parses Rust source). `readme =` in a `Cargo.toml` is not a build input (metadata only). Tests:
  `.github/scripts/md-build-inputs.test.mjs` (in `repo-guards`; includes "SYSTEM_FUNCTIONS.md is found on this tree,
  nothing unresolved").
- **`iac` (and `iac-guardrails`) runs only when `infra/` (any file) or `ci.yml` changed** on a pull request; pushes to `main` and manual
  runs always run it. No plugin cache between runs (decided T-0042: one AWS provider download per run, shared by
  every directory through `TF_PLUGIN_CACHE_DIR`; adding `actions/cache` would be one more third-party pin for ~10 s).
- `secret-scan` always runs (≈ 20 s; a secret can hide in a `.md` file too).
- **`e2e` runs only when `web/`, `packages/`, `tests/e2e/`, root `package.json` / `package-lock.json`, `.nvmrc` or
  `ci.yml` changed** on a non-docs-only pull request (T-0051); pushes to `main` and manual runs always run it.
  Chromium is cached with `actions/cache` (key = Playwright version + `tests/e2e/package-lock.json` hash); on a hit
  only the OS libraries are installed (`playwright install-deps chromium`).
- **`restore-drill` runs only when a non-`.md` file under `backend/migrations/`, `backend/crates/db/bootstrap/`
  (`roles.sql`) or `infra/monitoring/restore-drill/`, or `ci.yml`, changed** on a non-docs-only pull request (T-0061);
  pushes to `main` and manual runs always run it. Cost: one image pull + three drill runs (clean + two tampers),
  ≈ 15 s each locally (2026-12-10); the exact seconds are in the job summary.
- **`supply-chain` runs only when a non-`.md` file among `backend/Cargo.lock`, any `Cargo.toml` under `backend/`,
  `tests/isolation/Cargo.toml` / `Cargo.lock` / `.cargo/` (T-0106),
  `backend/.cargo/` or `.cargo/` (source replacement), `rust-toolchain.toml`, `.github/cargo-deny/`, the fixture runner
  or `ci.yml` changed** on a non-docs-only pull request (T-0068); pushes to `main` and manual runs always run it.
  Cost: toolchain install + one advisory-db clone + crates.io index for the fixtures, ≈ 1–2 min. Advisories published
  later are caught by the next push to `main` (a daily scheduled run is a follow-up idea, not built).
  Locally: `cargo-deny --manifest-path backend/Cargo.toml --locked --config .github/cargo-deny/deny.toml check
  advisories licenses sources` and `bash .github/scripts/cargo-deny-fixtures.sh <cargo-deny binary> .` (needs cargo,
  jq, git, network).
- `private-paths` and `touched-areas` always run (they are cheap and guard the public repo and ownership).
- **Per job family on a non-docs change (ci-throughput, 2026-12-27).** `.github/scripts/ci-scope.mjs` (tests:
  `ci-scope.test.mjs`, in `repo-guards`) gives the `changes` job three more outputs, each fail closed (any path outside
  the roots named here makes the family needed):
  - `rust` → `rust`, `rust-test (1..4)`, `isolation`: **not needed when every non-docs path is frontend** — `web/`,
    `packages/`, `tests/e2e/`, root `package.json` / `package-lock.json`. No Rust code reads those (no
    `include_str!` / fs read of `web/` or `packages/` under `backend/` or `tests/isolation/`).
  - `contract`: needed when `rust` is, or when `packages/api-client/` or the root npm files changed.
  - `node`, `node-test`: **not needed when every non-docs path is under `backend/` and none is a backend file the web/packages code
    reads.** Web tests read backend sources (`rolesModel.test.ts` → `backend/crates/access/src/catalog.rs`,
    `payrollModel.test.ts` → `payslip_pdf.rs`), so the list is computed from the tree: every `backend/<path>` text in a
    tracked non-`.md` file under `web/` or `packages/` (a folder covers everything below it, a bare `backend/` covers
    all). A string literal ending in `backend` (`'../backend'`) or a `backend\` separator is "unresolved" → every
    backend change runs `node` and `node-test`. `e2e` keeps its own rule (already off for backend-only changes).
  `ci-gate` shows `NOT NEEDED (frontend-only change …)` / `NOT NEEDED (backend-only change …)`, never PASS.
  Measured before (2026-12-27): a web-only PR ran `rust` 6 min + 3 × `rust-test` ≈ 14 min + `isolation` + `contract`
  4 min ≈ 65 runner-minutes it did not need.
- **Pushes to `main` are scoped too (ci-throughput).** The `changes` job diffs the pushed tree against the tree of the
  **last `main` push whose CI run succeeded** (`gh api …/workflows/ci.yml/runs?branch=main&event=push&status=success`,
  job permission `actions: read`), then applies the same rules as a PR (this overrides "pushes to `main` always run it" in the bullets above for `iac`, `e2e`, `restore-drill`, `keycloak-live` and the heavy jobs). A commit whose own run was cancelled
  (superseded) or failed is therefore always inside the next diff. Fail closed: no such run, the same commit, an API or
  fetch error → full pipeline. `supply-chain` always runs on a push to `main` (new RustSec advisories). Manual runs
  always run everything. Before: every records/docs merge ran the full 23-job pipeline on `main` (≈ 20 min, ≈ 120
  runner-minutes) plus a 19-minute staging dry-run image build.
- **deploy-staging dry run after a docs-only merge is skipped (ci-throughput).** In dry-run mode only (staging not
  enabled), `plan` diffs against the last successful `deploy-staging` run on `main`; if every changed path is
  `ai-workspace/` or a `.md` outside `backend/`, `web/`, `packages/`, `infra/`, mode = `skip` and `build` does not run.
  Live mode is never skipped. Pull-request dry runs are unchanged (they run only on deploy paths, incl.
  `backend/migrations/**` — that is why migration PRs show a `deploy-staging` run).

## Commit identity (T-0059)

Why: this repository is public; every commit carries an author and a committer e-mail forever (forks, clones,
Actions logs). Only GitHub noreply addresses may appear.

How each kind of commit gets its e-mail:
- **Commits made locally** (agents, `git commit`): `user.email` of the clone — must be the account's noreply address
  (`181655620+mohaxnan@users.noreply.github.com` in `C:\dev\Datropix_HR`'s config, shared by all worktrees). Checked
  on the PR (`HEAD^1..HEAD^2`), so a wrong address blocks the merge.
- **Merges, squashes, rebases and "Update branch" done on github.com** (and `gh pr merge`): GitHub creates the
  commit at merge time. **Committer** = `GitHub <noreply@github.com>` (web-flow). **Author** = the merging account's
  commit e-mail picked in the merge dialog; with "Keep my email addresses private" **off**, that is the account's
  primary (personal) address. The PR check never sees this commit (it does not exist yet) — the `push` check on
  `main` does, after the fact: `main` goes red and GitHub e-mails the pusher. It cannot un-publish the address.
- GitHub's PR test-merge commit (`refs/pull/N/merge`, the PR run's `HEAD`) is authored by the owning account's
  address too; it is never merged, so it is not checked.

The script **fails closed** (exit 2, nothing echoed) on anything it cannot read with confidence: an e-mail with a
character outside printable ASCII (`\x21`-`\x7e`; git keeps control characters inside an ident, so the log separators
could be forged), a record without exactly 3 fields or a 40-hex commit id, or a record count different from
`git rev-list --count <range>`. Offending addresses are masked as `j***@e***.com`: first character of the local part
and of the domain (only `[A-Za-z0-9]`, else `*`), and the text after the last dot only when it looks like a short TLD
(`^\.[a-z]{2,10}$`), else `.***`.

History already on `main` before this check is **not** re-checked on every push (it would make `main` red forever for
commits nobody can change without a history rewrite). A finding about it lives in the private repo (claude-devops,
2026-12-10) — Owner decision.

## Owner actions (outside the repo)

- [ ] **Commit e-mail privacy on every account that merges PRs** (T-0059), GitHub → Settings → Emails:
  "Keep my email addresses private" **ON** and "Block command line pushes that expose my email" **ON**. In the merge
  dialog the "Commit email" must show the `…@users.noreply.github.com` address. Check after the next merge: the
  `commit-identity` job on the `main` push run is green.
- [ ] **Claim the npm scope `@datropix`** on npmjs.org (free organization, no package published) so nobody else can
  publish `@datropix/*` (T-0044, dependency confusion). The `repo-guards` lockfile check catches a registry copy in
  CI; claiming the scope removes the risk at the source (a developer's `npm install` outside CI).

## Security notes

- Every `actions/checkout` sets `persist-credentials: false`: the job token is not written into `.git/config`, so
  later steps (which run PR code: cargo, npm, node) cannot read it from there.
- Workflow default is `contents: read`. The only write permission is `pull-requests: write` on
  `touched-areas-comment`, which checks out nothing and runs no PR code — it decodes the report produced by the
  read-only `touched-areas` job and calls the comments API. Paths in the report are untrusted text: the parser
  puts them in code spans and replaces backtick, `|` and control characters; owner names must be agent ids.
- Fork PRs get a read-only token from GitHub, so `touched-areas-comment` does not run for them (the report stays
  in the `touched-areas` job summary). Never switch to `pull_request_target` to "fix" that.

## Touched-areas report (T-0028, ADR-0014)

- Parser and tests: `.github/scripts/touched-areas.mjs`, `.github/scripts/touched-areas.test.mjs`
  (run locally: `node --test .github/scripts/touched-areas.test.mjs`). Node built-ins only, no npm install.
- Source: the table in `ai-workspace/team/OWNERSHIP.md` as it is in the PR (so a PR that edits OWNERSHIP.md is
  routed by its own new rows; that file is owned by claude-orch, so the change itself is visible in the report).
- Changed paths = `git diff --name-only --no-renames HEAD^1 HEAD` on the PR merge commit (a rename lists the old
  and the new path: both areas are touched).
- The comment starts with `<!-- touched-areas-report -->`; the job edits the bot's comment with that marker instead
  of adding a new one. Lists longer than 300 rows are cut in the comment (full list in the job log).

## Steps that are not active yet (visible skip, never a fake pass)

A step whose input does not exist yet prints a `::notice` titled "... SKIPPED" and a line in the run summary.
It turns on by itself when the owning card lands the file below. **Owning cards: follow these names exactly**
(or ask claude-devops to change the workflow — `.github/workflows/**` is claude-devops' lock).

| Step | Turns on when | Command CI runs | Owning card |
|------|---------------|-----------------|-------------|
| RLS catalog test | `backend/crates/db/tests/catalog.rs` exists | `cargo test -p db --test catalog --locked` (in `backend/`) | T-0009 |
| Contract drift check | root `package.json` has a `contract:check` script | `npm ci && npm run contract:check` (repo root; Rust toolchain + Node available) | T-0010 |
| Node lint/typecheck/test/build | at least one npm workspace (`web`, `packages/*`) has a `package.json` | `npm run lint\|typecheck\|test\|build --workspaces --if-present` | T-0011 |

Notes for the owning cards:
- **Database (T-0009, wired by T-0030):** the `rust` job and each `rust-test` shard have a throwaway PostgreSQL service,
  the GHCR copy of `public.ecr.aws/docker/library/postgres:17.6-alpine` (T-0275, "Images" below) pinned by digest — the same version as `infra/docker/docker-compose.yml`. Job env:
  - `TEST_DATABASE_ADMIN_URL=postgres://postgres:ci-throwaway@localhost:5432/postgres` — superuser of that
    throwaway instance (CI only, not a secret). The db harness (`backend/crates/db/src/testing.rs`) runs
    `bootstrap/roles.sql` with it and creates one migrated database per test.
  - `TEST_DATABASE_ROLE_PASSWORD=ci-throwaway-roles` — the password the harness gives the login roles.
  - The first `rust` / `rust-test` step checks the server answers as superuser and is exactly `17.6`; it fails otherwise.
  - Without a reachable Postgres the db tests **fail** (by design, they never skip).
  - **Changing the Postgres version** = one PR that changes the compose image, the CI `image:` (tag + digest; get the
    digest with `docker buildx imagetools inspect public.ecr.aws/docker/library/postgres:<tag>`), the `.github/image-mirror.txt` line, run.sh of the restore drill and `EXPECTED_POSTGRES_VERSION` together.
  The catalog test also runs inside the `rust-test` shards; the named step (shard 1) exists so the gate shows it explicitly.
- **Contract (T-0010):** `contract:check` must exit non-zero on drift and must work on a clean checkout after `npm ci`
  (it may call `cargo`). It must not need secrets or network services.
- **Web (T-0011):** nothing to wire — `@datropix/web`'s `lint`, `test` and `build` scripts are picked up automatically.

## Images: GHCR copies, no anonymous pull (T-0224, T-0275)

On 2026-12-16 Docker Hub refused the login that GitHub's hosted runners use by themselves (T-0224 moved every image to
public sources without login). On 2026-12-26 those anonymous sources failed several times an hour with
`toomanyrequests: Data limit exceeded` (public.ecr.aws, shared runner addresses). Now:

| Where | Source |
|-------|--------|
| ci.yml service containers (`rust`, `isolation`), restore-drill, the Alpine image of `iac`; `backend/Dockerfile` (`# syntax=` frontend, rust builder, distroless runtime) and the bootstrap acceptance Dockerfile (deploy-staging `build`) | this repo's GHCR copies `ghcr.io/mohaxnan/ci-mirror/<name>:<tag>@sha256:<digest>`, pulled with the job's own token `github.token` (`packages: read`) |
| keycloak-live (compose stacks that are also the local dev / demo stacks), perf.yml | public sources as before (T-0224 table below), pre-pulled with retries in keycloak-live |

- **List**: `.github/image-mirror.txt`, one `<source>/<name>:<tag>@sha256:<digest>` per line. Workflow
  `mirror-images.yml` (logic `.github/scripts/mirror-images.sh`) copies each line on push to main, by hand
  (`workflow_dispatch`) and weekly, and fails unless the copy answers with the same digest (sha256 of the raw
  manifest). Same digest = same bytes, so every digest pin is unchanged. On a pull request it only **verifies**
  (job `verify`, `packages: read`, nothing pushed): each copy answers with its digest, or its source serves that digest
  (the copy is then made after the merge). PR code never moves the shared tags (T-0116 s697-1).
- **Guard** (repo-guards, `.github/scripts/image-mirror.test.mjs`): every reference to a copy is pinned and equals its
  list line; every `image:` of ci.yml / deploy-staging.yml and every FROM / `# syntax=` of the CI-built Dockerfiles
  uses a copy; no workflow has `secrets.<name>`; a job with `packages: write` runs only on push / dispatch / schedule;
  every `docker login` step sets its own `DOCKER_CONFIG`.
- **Token**: always `${{ github.token }}` (the job token), never `secrets.*` (public-repo rule, AREA.md I3). A service
  container gets `credentials:`; a `docker pull` goes through `.github/scripts/pull-images.sh` (throwaway docker
  config, removed at the end, 5 attempts with waits 15/30/60/120 s); the deploy `build` job logs in to its own docker
  config under `RUNNER_TEMP` (never `~/.docker/config.json`), passes it only to the two image-build steps and deletes
  it right after them (`if: always()`, before `npm ci`).
- **New or bumped image**: check the source first (`docker buildx imagetools inspect <source>:<tag>`). Either (a) one
  PR with the list line only (its `verify` job checks the source digest), merge, the push to main makes the copy, then
  a second PR changes the references; or (b) one PR with both, and a maintainer runs mirror-images by hand on that PR
  branch (Actions → mirror-images → Run workflow → the branch) before its CI is re-run. Without (a) or (b) the PR's
  jobs that pull the new copy fail.
- **Never enable GHCR "delete untagged versions"** (package settings or a cleanup action) on `ci-mirror/*`. A bumped
  or re-copied tag leaves the previous digest untagged while main (or an open PR) still pins it by digest; deleting
  it breaks every job that pulls it (T-0116 s697-4). Remove an old version only after no tracked file pins its digest.
- **Visibility**: new GHCR packages are private; the packages are linked to this repo, so only its workflows (same-repo
  branches) can pull them. **Outside contributors (fork PRs) cannot**: their `rust`, `rust-test` and `isolation` jobs (Postgres
  service), the restore drill and the `iac` Alpine step fail at the image pull, and mirror-images `verify` is skipped.
  Accepted trade-off while the repo has no outside contributors (T-0116 s697-5): a maintainer re-runs such a change
  from a same-repo branch. Making the packages public (Owner decision) would allow anonymous
  pulls, fork PRs, local builds without `docker login ghcr.io`, and perf.yml without a token.

Public sources (T-0224) — still used by the local files and as the copies' sources; no source needs a login:

| Image | Source |
|-------|--------|
| `postgres`, `alpine`, `rust` (Docker official images) | `public.ecr.aws/docker/library/…` |
| `mailpit`, `seaweedfs` | `ghcr.io/axllent/mailpit`, `ghcr.io/chrislusf/seaweedfs` (the publishers' own copies) |
| BuildKit Dockerfile frontend | `mirror.gcr.io/docker/dockerfile`, pinned by digest |
| Keycloak, distroless | `quay.io`, `gcr.io` |

`infra/docker/docker-compose.yml` (local dev only) still names Docker Hub.

## Time budget

Target: whole pipeline under ~10 minutes (jobs run in parallel). The Rust build is cached with `Swatinem/rust-cache`
(key includes the toolchain and `Cargo.lock`); npm downloads are cached by `actions/setup-node`.

Rule (T-0081): a job's typical runtime stays **under 50 % of its `timeout-minutes`**. When a job grows past that,
split it (parallel jobs / matrix shards) before raising the timeout. Timeouts in `ci.yml`:

| Job | `timeout-minutes` | Typical runtime |
|-----|-------------------|-----------------|
| `changes`, `private-paths`, `touched-areas-comment`, `ci-gate` | 2 | seconds |
| `repo-guards`, `secret-scan`, `commit-identity`, `touched-areas` | 3 | < 1 min |
| `node` (lint, typecheck, build) | 10 | ~2–2.5 min |
| `node-test (1)`, `(2)` (one Vitest shard each; shard 1 + the other workspaces) | 10 | see below |
| `e2e`, `restore-drill`, `supply-chain` | 10 | — |
| `rust` (fmt, clippy, force-warn, smoke test) | 20 | ~5–6 min (see below) |
| `rust-test (1)` … `(4)` (one nextest shard each; shard 1 + doc tests, cluster-role test, catalog test) | 45 | ~10–15 min (warm or cold; see below) |
| `contract` | 15 | — |
| `isolation` (fmt, clippy, build + 38 tests of `tests/isolation`, T-0106) | 20 | see T-0106 evidence |
| `iac` (fmt, init/validate/`terraform test`, deploy script tests) | 10 | ~1–1.5 min |
| `iac-guardrails (1)` … `(4)` (one shard each of `test-guardrails.sh`) | 10 | see T-0081 evidence |

`node` (2026-12-29, T-0116 qa29-10): one job ran lint, typecheck, tests and build. In 21 full runs on 2026-12-28/29 it took
5m27s – 9m59s, and two more (52491199915, 52488068751 attempt 1) were cut at the 10-minute limit in Build with every test
passed: 243–469 s of tests + 84–147 s of the rest, both following the runner's speed. Now `node` = lint, typecheck, build;
`node-test` = the tests in 2 Vitest shards (229 web test files → 115 + 114). When the suite grows: add a matrix leg.

`rust` (2026-12-16): the limit was 15 minutes; a run on PR #406 was cancelled at 15:00 in the smoke test after all tests
had passed. 25 minutes stops that cut but does **not** meet the 50 % rule on a slow runner: the job still has to be split
or its tests run in parallel (options with measurements: T-0116, d409-1 … d409-5).
2026-12-19: 25 → 40 minutes. On main the job took 16m19s (295d18d1), 16m51s (c006ebbc) and 23m57s (e8691b4e); on PR
#553 attempt 1 was cancelled at 25m16s and attempt 2 passed in 22m28s. Still not the 50 % rule: split the DB tests into
their own job or speed them up (T-0116). Where the time goes:

| Part of the job | Before (5 runs) | With `CARGO_PROFILE_DEV_DEBUG=line-tables-only` (2 runs) |
|---|---|---|
| `cargo test`: compile + link, warm cache | 181–281 s | 116 s |
| `cargo test`: compile + link, partly or fully cold | 263–287 s | 180 s |
| `cargo test`: running the tests | 209–397 s | 189 s, 371 s (runner speed; both runs also had Postgres `fsync` off, since removed — d409-4) |
| Saved cache / time to restore it | ~2250 MB / 64–89 s | 1118 MB / 20 s |
| Smoke test (rebuilds the api **without** the `test-util` feature — on purpose, the only step that links it so) | 49–60 s (4 runs) | 54–63 s |

2026-12-26: split. A run of PR #727 (51921374668) was cancelled at the 40-minute limit 0.3 s after `cargo test
--workspace` finished, so the catalog and smoke steps never ran; main itself took 35m50s, 37m42s, 38m09s and 27m14s
that morning. The cache was not the problem (a `Cargo.lock` change restores the previous cache through rust-cache's
restore key, "full match: false"; the test build then took 4m56s): **running** the ~170 test binaries one after the
other took ~30 minutes, mostly one database per test, a few at a time. Now `rust` keeps fmt, clippy, force-warn and the
smoke test, and the tests run in `rust-test`: 4 shards (3 until 2027-01-02) × cargo-nextest (each test its own process, 4 at a time per
shard, every test in exactly one shard by `--partition hash:k/3`). Measured on PR #739 (run 51926724894):

| | attempt 1 (rust-test had no cache at all) | attempt 2 (warm) | run 51930221093 (warm) |
|---|---|---|---|
| `rust` | 5m16s | 6m14s | 4m55s |
| `rust-test (1)` / `(2)` / `(3)` | 12m58s / 14m59s / 12m35s | 11m40s / 9m39s / 10m16s | 13m01s / 13m10s / 14m50s |
| of which: build the test binaries | 5m47s – 6m58s | 3m30s – 4m26s | 4m23s – 4m30s |
| of which: nextest run (631 / 607 / 583 tests) | 331 s / 445 s / 372 s | 367 s / 312 s / 342 s | 441 s / 479 s / 586 s |
| shard 1 extras: doc tests, cluster-role test, catalog test | 0m50s | 0m32s | 0m35s |

The limit is 35 minutes (not 30) as a margin: the slowest shard is set by its slowest single tests, which vary with the runner.

The floor of a shard is its slowest single test: `api::permission_matrix every_default_role_against_every_endpoint` (394–414 s) and `callers_without_a_usable_membership_are_refused_everywhere` (up to 467 s).
A 4th shard would not make the longest shard shorter until that test is split (issue
2026-12-26_1215_backend-tests-run-in-parallel-processes). When the suite grows: add a matrix leg (nothing else changes).

`line-tables-only` keeps file and line in backtraces and changes neither debug assertions nor release builds. Changing any
`CARGO_*` variable of the job changes its cache key: the next run on `main` and on each open PR starts cold once.

`iac` history: until T-0081 one job ran Terraform **and** the guardrail tests: ~8 m 20 s of 10 min (guardrail tests
alone ~7 m 20 s – 7 m 35 s, one run timed out). Now `test-guardrails.sh` runs as 4 parallel shards
(`GUARDRAIL_SHARD=k/4`: tests k, k+4, k+8, …; the shard count comes from `strategy.job-total`, so the matrix list
and n cannot disagree). Every test runs in exactly one shard, a shard that runs no test fails, and a `skip`/`SKIP`
line (git or terraform missing) fails the shard in CI. The shard total must equal the unsharded count (256 at
T-0081). If the guardrail suite grows again, add a matrix leg — nothing else changes.

## Branch protection for `main` — steps for the Owner

> **Public repo (ADR-0015, Owner 2026-12-07):** the repository becomes public after the T-0037 sanitization, which
> makes branch protection available on GitHub Free (it returned 403 while the repo was private). Apply the steps
> below once the repo is public. Until then PROTOCOL §5 still applies: nobody merges unless `ci-gate` is green.
> Public-repo rules: workflows use `pull_request` (never `pull_request_target`), GitHub-hosted runners only, and no
> `secrets.*` — fork PRs stay safe. Never add a self-hosted runner.

> **Second point to decide: "1 approving review".** Every agent pushes as the same GitHub account (`MOHAM-ALT`), and
> GitHub never lets a PR's author approve their own PR. With "1 approval required", every PR would wait forever
> unless an admin bypasses the rule. Options: (a) add a second GitHub account (e.g. a reviewer account used only by
> claude-qa) as a collaborator, and its approval counts; or (b) require 0 GitHub approvals and keep review in
> `ai-workspace/reports/reviews/` (as today). Recommendation: (a).

When the plan allows it, on github.com:

1. Open the repo → **Settings** → **Branches** → **Add classic branch protection rule**.
2. **Branch name pattern:** `main`
3. Tick **Require a pull request before merging**
   - **Require approvals:** `0` while every agent shares one GitHub account (review stays in `ai-workspace/reports/reviews/`).
     Change it to `1` only after a second (reviewer) account exists — see point "1 approving review" above.
   - Tick **Dismiss stale pull request approvals when new commits are pushed**
4. Tick **Require status checks to pass before merging**
   - Tick **Require branches to be up to date before merging**
   - In the search box type `ci-gate` and select it (it appears after the workflow has run once on a PR).
5. Tick **Require conversation resolution before merging**
6. Tick **Do not allow bypassing the above settings** (applies to admins too)
7. Leave **Allow force pushes** and **Allow deletions** unticked.
8. Click **Create**.

Same thing from a terminal (Owner only, after the plan change). `required_approving_review_count` is `0` on purpose:
with a single shared account, `1` means no PR can ever merge. Raise it to `1` only once a separate reviewer account exists.

```bash
gh api -X PUT repos/mohaxnan/Datropix_HR/branches/main/protection --input - <<'JSON'
{
  "required_status_checks": { "strict": true, "checks": [ { "context": "ci-gate" } ] },
  "enforce_admins": true,
  "required_pull_request_reviews": { "required_approving_review_count": 0, "dismiss_stale_reviews": true },
  "required_conversation_resolution": true,
  "restrictions": null,
  "allow_force_pushes": false,
  "allow_deletions": false
}
JSON
```

Check it: `gh api repos/mohaxnan/Datropix_HR/branches/main/protection --jq '.required_status_checks.checks'`
must show `ci-gate`.
