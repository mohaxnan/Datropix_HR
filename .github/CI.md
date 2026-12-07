# CI — the merge gate for `main` (T-0013)

Workflow: `.github/workflows/ci.yml`. It runs on every pull request, on every push to `main`, and by hand
(`workflow_dispatch`). Runner: `ubuntu-24.04` (so the SIGTERM shutdown path really runs).

## Jobs

| Job | What it proves | Fails when |
|-----|----------------|-----------|
| `rust` | Toolchain pinned by `rust-toolchain.toml`; `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; RLS catalog test; smoke test | any format diff, any clippy warning, any failing test, or the api binary does not answer `GET /health` with `status: OK` and does not exit 0 after SIGTERM with the "shutdown signal received (sigterm)" and "api stopped" log lines |
| `node` | `npm ci` (exact lockfile), then `lint`, `test`, `build` in every npm workspace that defines the script | lockfile out of date, or any lint/test/build failure |
| `contract` | `npm run contract:check` (OpenAPI contract vs the server's served document) | the contract and the server disagree |
| `private-paths` | No file from the private companion repo (ai-workspace/PRIVATE-REPO.md, ADR-0015) is in the public tree | a known private path (or `ai-workspace/conversations/**`, `ai-workspace/knowledge/jisr/**`, any `*.docx`) is tracked |
| `ci-gate` | All jobs above ended with `success` | any job failed, was cancelled, or was skipped |

`ci-gate` is the **one** status check to mark as required. A new job added later only needs to be listed in
its `needs:`; the branch protection setting does not change.

All third-party actions are pinned to a full commit SHA (tag in a comment). Bump them on purpose in their own commit.

## Steps that are not active yet (visible skip, never a fake pass)

A step whose input does not exist yet prints a `::notice` titled "... SKIPPED" and a line in the run summary.
It turns on by itself when the owning card lands the file below. **Owning cards: follow these names exactly**
(or ask claude-devops to change the workflow — `.github/workflows/**` is claude-devops' lock).

| Step | Turns on when | Command CI runs | Owning card |
|------|---------------|-----------------|-------------|
| RLS catalog test | `backend/crates/db/tests/rls_catalog.rs` exists | `cargo test -p db --test rls_catalog --locked` (in `backend/`) | T-0009 |
| Contract drift check | root `package.json` has a `contract:check` script | `npm ci && npm run contract:check` (repo root; Rust toolchain + Node available) | T-0010 |
| Node lint/test/build | at least one npm workspace (`web`, `packages/*`) has a `package.json` | `npm run lint\|test\|build --workspaces --if-present` | T-0011 |

Notes for the owning cards:
- **Database (T-0009):** the `rust` job has a throwaway PostgreSQL service. `DATABASE_URL=postgres://ci:ci@localhost:5432/datropix_ci`
  (a superuser of that throwaway instance — CI only, not a secret). Tests must create their own roles/schema from it
  (e.g. run migrations, then connect as `app_user`). The image is `postgres:18` — **provisional**: T-0009 pins the
  project's PostgreSQL major version; the CI image must then be changed to match (claude-devops).
  The catalog test also runs inside `cargo test --workspace`; the named step exists so the gate shows it explicitly.
- **Contract (T-0010):** `contract:check` must exit non-zero on drift and must work on a clean checkout after `npm ci`
  (it may call `cargo`). It must not need secrets or network services.
- **Web (T-0011):** nothing to wire — `@datropix/web`'s `lint`, `test` and `build` scripts are picked up automatically.

## Time budget

Target: whole pipeline under ~10 minutes (jobs run in parallel). The Rust build is cached with `Swatinem/rust-cache`
(key includes the toolchain and `Cargo.lock`); npm downloads are cached by `actions/setup-node`.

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
   - **Require approvals:** `1` (only after point "1 approving review" above is settled)
   - Tick **Dismiss stale pull request approvals when new commits are pushed**
4. Tick **Require status checks to pass before merging**
   - Tick **Require branches to be up to date before merging**
   - In the search box type `ci-gate` and select it (it appears after the workflow has run once on a PR).
5. Tick **Require conversation resolution before merging**
6. Tick **Do not allow bypassing the above settings** (applies to admins too)
7. Leave **Allow force pushes** and **Allow deletions** unticked.
8. Click **Create**.

Same thing from a terminal (Owner only, after the plan change):

```bash
gh api -X PUT repos/MOHAM-ALT/Datropix_HR/branches/main/protection --input - <<'JSON'
{
  "required_status_checks": { "strict": true, "checks": [ { "context": "ci-gate" } ] },
  "enforce_admins": true,
  "required_pull_request_reviews": { "required_approving_review_count": 1, "dismiss_stale_reviews": true },
  "required_conversation_resolution": true,
  "restrictions": null,
  "allow_force_pushes": false,
  "allow_deletions": false
}
JSON
```

Check it: `gh api repos/MOHAM-ALT/Datropix_HR/branches/main/protection --jq '.required_status_checks.checks'`
must show `ci-gate`.
