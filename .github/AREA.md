# AREA — `.github/` (CI merge gate and repo automation)

Owner: **claude-devops** · Second reviewer: **claude-security** (ai-workspace/team/OWNERSHIP.md) · Change map per ADR-0014 §2.
Human intro and branch-protection steps: [CI.md](CI.md) (no README.md here on purpose: GitHub would show it instead of the root README).

## 1. Purpose
Runs the checks that decide whether a pull request may merge into `main`, and reports which areas a PR touches.
`ci-gate` is the one required status check. `deploy-staging.yml` (T-0053) deploys **staging only**, after green CI on
a merge to `main`, and only once the Owner sets `STAGING_DEPLOY_ENABLED=true`; until then it is a dry run. Nothing
here deploys production.

## 2. Entry points / public interface
| File | What it is | Who relies on its names |
|------|-----------|-------------------------|
| `workflows/ci.yml` | The merge gate. Triggers: `pull_request`, `push` to `main`, `workflow_dispatch`. Jobs: `changes`, `rust`, `node`, `e2e`, `contract`, `iac`, `repo-guards`, `private-paths`, `secret-scan`, `touched-areas`, `touched-areas-comment`, `ci-gate` | Branch protection requires the check named **`ci-gate`**; `deploy-staging.yml` listens for the workflow **name `CI`** |
| `workflows/deploy-staging.yml` (T-0053) | Staging deploy. Triggers: `workflow_run` of `CI` (completed, success, event `push`, branch `main`), `pull_request` on the deploy paths (dry run), `workflow_dispatch` (dry run by default). Jobs: `plan` → `dry-run` **or** `deploy` (environment `staging`, OIDC). Runs `infra/deploy/{build-images,deploy,test-deploy}.sh` | repo/environment variables `STAGING_DEPLOY_ENABLED`, `AWS_DEPLOY_ROLE_ARN`, `AWS_REGION`, `ECR_REGISTRY`, `WEB_BUCKET`, `CF_DISTRIBUTION_ID`, `BOOTSTRAP_STATE_MACHINE_ARN`, `STAGING_API_URL` (infra/deploy/README.md) |
| `scripts/touched-areas.mjs` | OWNERSHIP.md parser + report (CLI `--ownership --paths --out`) | `touched-areas` job |
| `scripts/touched-areas.test.mjs`, `scripts/fixtures/` | Parser tests and the no-fallback fixture | `touched-areas` job |
| `scripts/private-paths.mjs`, `scripts/private-paths.test.mjs`, `scripts/fixtures/private-paths-bypass.txt`, `scripts/fixtures/private-paths-variants.txt` | Public-tree guard rules (case-insensitive, any folder depth, any separator) + tests + path-only fixtures (8 T-0037 m2 + 51 T-0057 review variants) | `private-paths` job |
| `scripts/npm-scope-guard.mjs` (+ `.test.mjs`) | Fails when an `@datropix/*` lockfile entry is not a local workspace link (T-0044, dependency confusion) | `repo-guards` job |
| `scripts/clippy-allow-guard.mjs` (+ `.test.mjs`) | Text layer: finds clippy `disallowed_*` switch-offs and config-file forms in `backend/`; allow-list = workflow env `CLIPPY_ALLOW_LIST` in ci.yml (T-0043) | `repo-guards` job |
| `scripts/clippy-forcewarn-check.mjs` (+ `.test.mjs`), `scripts/clippy-forcewarn-fixture.mjs`, `scripts/fixtures/clippy-forcewarn/` | Semantic layer (T-0043 rounds 3–4): checks the JSON of `cargo clippy -- --force-warn clippy::disallowed_*` (dev pass + production `--release` pass, union) against the same allow-list, and `cargo metadata` (no local crate outside the workspace); the fixture (+ `fixtures/clippy-forcewarn-outside/`) proves every seeded hidden-use and path form is reported | `rust` job (checker + fixture), `repo-guards` (unit tests) |
| `scripts/dockerfile-build-pin.mjs`, `scripts/canonical/backend-Dockerfile.txt` | T-0043 round 6 allow-list: `backend/Dockerfile` must equal the canonical copy (comments/blank lines/trailing spaces excepted); extracts the `cargo build` tokens the production clippy pass repeats. A Dockerfile build-shape change updates the copy in the same diff (`--print`) | `repo-guards` job (step "Dockerfile build pin" + unit tests); claude-backend (owner of `backend/Dockerfile`) |
| `secret-scan/fixtures/FAKE-secrets.txt`, `secret-scan/selftest.toml`, root `.gitleaks.toml` | Seeded FAKE secrets, the no-allow-list self-test config, the repo scan config | `secret-scan` job |
| `CI.md` | Job table, hook conventions, cost and security notes, branch protection steps | every card that adds a CI hook |

Hooks other areas plug into (names are a contract — CI.md "Steps that are not active yet"):
`backend/crates/db/tests/catalog.rs` (RLS catalog step) · root `package.json` script `contract:check` · npm workspace
scripts `lint` / `typecheck` / `test` / `build` · `ai-workspace/team/OWNERSHIP.md` table header
`| Path pattern | Owner | Second reviewer |` · job env `TEST_DATABASE_ADMIN_URL`, `TEST_DATABASE_ROLE_PASSWORD`, `EXPECTED_POSTGRES_VERSION`.

## 3. Invariants (must never break)
| # | Invariant | Guarded by |
|---|-----------|-----------|
| I1 | `ci-gate` fails unless every job in its `needs:` succeeded; `rust` / `node` / `contract` may be skipped only when `changes` succeeded with `heavy=false`, `iac` only when `changes` succeeded with `infra=false`, and `e2e` only when `changes` succeeded with `e2e=false`; they then show **NOT NEEDED**, never PASS | `ci-gate` step "Every job succeeded or was explicitly not needed" (runs on every PR) · adding a new job to `needs:` = **manual check** |
| I2 | A step whose input does not exist yet prints a `::notice` "SKIPPED" — never a fake pass | **manual check** (read the step) |
| I3 | Public-repo safety, in **every** workflow file under `.github/workflows/`: `pull_request` (never `pull_request_target`), GitHub-hosted runners only, no `secrets.*`. The one `workflow_run` trigger is `deploy-staging.yml`, and its live path runs only for a CI run with event `push` on `main` (never PR code) | **manual check** (`git grep -nE 'pull_request_target\|self-hosted\|secrets\.' .github/workflows/` must print nothing; `git grep -n workflow_run .github/workflows/` = deploy-staging only) |
| I4 | Least privilege, in **every** workflow file: default `contents: read`; write permissions only: `pull-requests: write` on `touched-areas-comment` (checks out nothing, runs no PR code) and `id-token: write` on `deploy-staging.yml` job `deploy` (environment `staging`, locked to branch `main` by an Owner setting that job `plan` checks fail-closed; the AWS role trusts only `repo:mohaxnan/Datropix_HR:environment:staging`). The `deploy` job runs no package manager and no build: npm/Docker build code runs in job `build` without id-token; every checkout has `persist-credentials: false` | **manual check** (claude-security reviews every permission change) |
| I13 | Staging deploy order: images built with `APP_VERSION=<sha>` pass the amd64 / user 65532 checks → the deploy job loads exactly the built image ids → bootstrap state machine SUCCEEDED → services rolled → `/health` `version` = the commit SHA; a failed migration rolls nothing; dry run calls no AWS | `infra/deploy/test-deploy.sh` (job `iac` and `deploy-staging` `build`) + `build-images.sh` / `load-images.sh` checks + guardrail **G12** |
| I5 | Every third-party action is pinned to a full commit SHA (tag in a comment) | **manual check** |
| I6 | No file from the private companion repo is tracked in this public repo, in any letter case | job `private-paths` + 63 tests in `scripts/private-paths.test.mjs` (8 T-0037 m2 bypass fixtures, 51 depth/separator/word-order/file-type/Windows-aliasing variants, no weakening vs the old list, look-alikes not flagged, current tree clean) |
| I6b | No secret in the tree or in any PR commit; the only allow-listed path is the one FAKE fixture file (exact name); the scanner is pinned by sha256 | job `secret-scan` (self-test proves detection + path-exact allow-list on every run) · keys/certs/`.env.*`/`*.tfvars` also gitignored (root `.gitignore`) |
| I7 | Every changed path has an owner in OWNERSHIP.md; a broken table fails, never an empty report | job `touched-areas` + tests `CLI fails (exit 1) when a changed path has no owner — fixture`, `malformed tables fail loudly` |
| I8 | The CI Postgres service is the same version as local dev (`17.6`) | `rust` step "PostgreSQL service is up, reachable and the pinned version" (CI side) · compose side = **manual check** |
| I9 | Docs-only skip only for paths under `ai-workspace/` or ending in `.md`, only on `pull_request`; no build input is a `.md` file | `changes` job `case` pattern · "no build input is markdown" = **manual check** (`git grep -nE 'include_str!\|include_bytes!\|readme *=' backend web packages contracts`) |
| I11 | clippy `disallowed_methods` / `disallowed_types` (route rule T-0031, extractor rule T-0025) are switched off only in files on `CLIPPY_ALLOW_LIST` in ci.yml; a new entry needs claude-devops **and** claude-security sign-off; groups, rustc `warnings`, macro-built lint attributes, `#[path]`, `include!`, `cfg(clippy)`, `*.toml` switch-offs, extra clippy configs and `.cargo/config*` never; every USE clippy sees (force-warn, dev pass AND production `--release` pass with the Dockerfile selection) is in a listed file; every local path crate is a workspace member (so clippy lints it) | text: `repo-guards` step "No new allow(clippy::disallowed_*) in backend/ (text layer)" + 25 tests · semantic: `rust` steps "Clippy force-warn — …" + "Force-warn layer proof — seeded fixture" + 18 tests |
| I12 | Every `@datropix/*` package comes from this repo (workspace link), never from a registry | `repo-guards` step "Every @datropix/* package is a local workspace link" + test `a registry copy of @datropix/* fails — fixture` and 8 others · scope claimed on npmjs.org = **Owner action** (CI.md) |
| I10 | The `iac` job is offline (no cloud credentials, no `secrets.*`, `init -backend=false`, committed lock files read-only) and covers every directory with `*.tf` under `infra/`; it is skipped only on a PR that touches none of `infra/`, `ci.yml`, `deploy-staging.yml`, `backend/Dockerfile` | `iac` steps "No cloud credentials in this job" + "init (no backend) + validate + test, every env root and module" (directory list found with `find`, not hard-coded) · trigger = `changes` job `case` |
| I12 | The `e2e` job runs `tests/e2e` on chromium (retries 0) on every non-docs-only PR touching `web/`, `packages/`, `tests/e2e/`, root npm files, `.nvmrc` or `ci.yml`, and on every push to `main`; its artifact holds only the Playwright report/results (no env, no secrets) | `e2e` job + `changes` job `case` · red proof = throwaway PR with a failing spec (T-0051 card Evidence) |

## 4. How to change things safely
- **Add a CI job:** add it under `jobs:`, add its id to `ci-gate.needs`, add a row to the CI.md job table and to §2 above.
  If it must be skipped on docs-only PRs, give it `needs: changes` + `if: needs.changes.outputs.heavy == 'true'` **and**
  add its id to the `IN("rust", "node", "contract")` list in `ci-gate` — otherwise its skip fails the gate.
- **Bump an action:** replace the SHA and the tag comment in every place it is used (`git grep -n '<action>@' .github`),
  in its own commit; read the action's release notes for permission or input changes.
- **Change the Postgres version:** one PR changes the compose image, the CI `image:` (tag + index digest from
  `docker buildx imagetools inspect postgres:<tag>`) and `EXPECTED_POSTGRES_VERSION` together (CI.md, Database notes).
- **Change OWNERSHIP.md matching rules** (glob syntax, columns): change `scripts/touched-areas.mjs` and its tests in the
  same PR; run `node --test .github/scripts/touched-areas.test.mjs`. Keep the header text, or update `HEADER` in the parser.
- **Make a docs path "heavy" again** (e.g. a crate starts using `include_str!("README.md")`): narrow the `case` in the
  `changes` job in that same PR.
- **Give a job more permissions:** job-level `permissions:` only, never workflow-level; claude-security sign-off; record why in a comment next to it.

## 5. Guarding tests
| Test | Where | Run |
|------|-------|-----|
| 12 parser tests: `parses every row with owner and second reviewer ("—" means none)`, `exact file pattern matches only that path`, `** glob matches any depth, * stays inside one segment`, `last matching row wins (specific row after general row overrides it)`, `a path that matches no row is reported as unowned`, `regex metacharacters in patterns are literal`, `report groups paths by owner, sorted, de-duplicated, with the marker first`, `untrusted path text cannot break out of its code span or the table`, `malformed tables fail loudly`, `the real OWNERSHIP.md parses and its first row is the ** fallback`, `CLI fails (exit 1) when a changed path has no owner — fixture`, `CLI succeeds (exit 0) on the real OWNERSHIP.md, including an empty change list` | `.github/scripts/touched-areas.test.mjs` | `node --test .github/scripts/touched-areas.test.mjs` (also the `touched-areas` job, "Parser tests") |
| IaC checks + guardrails G1–G12 (each seeded violation must fail) + 19 deploy/build/load script tests (stub AWS / docker) | job `iac` (Terraform fmt/validate/test, `infra/scripts/test-guardrails.sh`, `infra/deploy/test-deploy.sh`) | every CI run that touches `infra/`, `ci.yml`, `deploy-staging.yml` or `backend/Dockerfile`, every push to `main` |
| Image + web build + checks (no id-token), then deploy plan | `deploy-staging.yml` jobs `build` → `dry-run` | PRs touching the deploy paths, every merge to `main` while staging is not enabled, manual runs |
| Browser E2E (G4) | job `e2e` (Playwright, `tests/e2e`, chromium) | every CI run that touches web/, packages/, tests/e2e/, root npm files, .nvmrc or ci.yml; every push to `main` |
| 9 npm-scope tests (real lockfiles pass; registry copy fails; nested / aliased copies; bad link targets; subfolder lockfile; v1 / unreadable / none fail) | `.github/scripts/npm-scope-guard.test.mjs` | `node --test .github/scripts/npm-scope-guard.test.mjs` (also `repo-guards`) |
| 41 force-warn checker tests (ci.yml passes exactly the force-warn flags; production pass = the Dockerfile's full cargo build command, `--config` included; round 6 allow-list: `backend/Dockerfile` equals the committed canonical copy `canonical/backend-Dockerfile.txt`, comments/blank lines/trailing spaces may change, directives + indentation may not, 13 single-line forms on the neutral fixture all refused, CLI exit codes; round 5 deny-list parser kept as layer 2 on the neutral fixture `fixtures/dockerfile-pin/neutral.Dockerfile`: extra --config, ENV/ARG, inline prefix, second/wrapped cargo, +toolchain, cargo config, SHELL/ONBUILD/heredoc; unlisted file / wrong lint / over sites= / macro chain through an unlisted file / outside repo / target/ fail; stale entry or empty run fails; two-pass union; metadata: outside path dep / excluded in-tree crate / [patch] path fail, registry+git pass; CLI exit codes) + the cargo fixture proof (f01–f12, p01–p02) | `.github/scripts/clippy-forcewarn-check.test.mjs`, `clippy-forcewarn-fixture.mjs` | `node --test …check.test.mjs` (also `repo-guards`) · `node .github/scripts/clippy-forcewarn-fixture.mjs` (needs cargo; `rust` job) |
| 25 clippy-guard tests (round 3 adds: fixture crates f01–f10 seen by the text layer too; raw-id, include!, cfg_attr(path), cfg(clippy); C-string lexing; decoded TOML strings / multi-line arrays; CLIPPY_* / wrappers / [env] / proc-macro; extra clippy.toml / .cargo/config; max=/sites= parsing. Earlier: real backend passes with the ci.yml list; new allow in unlisted file fails; multi-line / expect / cfg_attr / old names caught; groups and `warnings` fail; macro-built forms fail; comments/strings ignored; per-file lint + max; Cargo.toml table/dotted/inline / rustflags / repo-root .cargo config; #[path]; target/ ignored; broken list fails) | `.github/scripts/clippy-allow-guard.test.mjs` | `node --test .github/scripts/clippy-allow-guard.test.mjs` (also `repo-guards`) |
| Public-tree guard | job `private-paths`: "Guard tests" (`node --test .github/scripts/private-paths.test.mjs`) then "No private file is tracked in the public tree" | every CI run; locally `node --test .github/scripts/private-paths.test.mjs` |
| Secret scan + self-test (seeded FAKE fixture) | job `secret-scan` | every CI run |
| Gate logic | job `ci-gate`, step "Every job succeeded or was explicitly not needed" | every CI run (proof: a code PR shows all PASS; a docs-only PR shows NOT NEEDED) |
| Workflow syntax | GitHub parses `ci.yml` on push; a syntax error shows as a failed run with no jobs | every push |

## 6. Dependents
- **Everyone who merges:** branch protection on `main` requires `ci-gate` (CI.md, "Branch protection").
- **claude-orch:** routes owner sign-offs from the `touched-areas` report / PR comment (ADR-0014 §3).
- **claude-db** (T-0009): db tests need the Postgres service and its env; RLS catalog step file name.
- **claude-backend** (T-0010): `contract:check` script; smoke test expects `GET /health` → `status: OK` and a graceful SIGTERM stop with the log lines named in CI.md.
- **claude-web** (T-0011): workspace scripts `lint` / `typecheck` / `test` / `build`.
- **All agents:** `ai-workspace/team/OWNERSHIP.md` must stay parseable (owner and reviewer cells = agent ids or `—`).
