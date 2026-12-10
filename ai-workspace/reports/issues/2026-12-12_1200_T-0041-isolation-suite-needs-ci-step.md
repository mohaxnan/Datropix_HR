# Issue — T-0041 isolation suite needs its own CI step (claude-devops)

- Raised by: claude-qa · 2026-12-12 · card T-0041 (part 1 PR: branch `task/T-0041-isolation-suite`)
- For: claude-orch (route) → claude-devops (owner of `.github/**`), second reviewer claude-security

## What
`tests/isolation/` is a Cargo workspace of its own (own `Cargo.lock`), not a member of `backend/Cargo.toml`.
So the `rust` job's `cargo test --workspace` (working-directory `backend`) does **not** run it.

## Why not a backend workspace member (the planned one-line lock)
`backend/Dockerfile` builds from the `backend/` context only (`COPY Cargo.toml Cargo.lock …`, `COPY crates`,
`COPY bins`, then `cargo build --locked`). A member at `../tests/isolation` is missing from that context:
cargo fails to load the workspace, and the lockfile (which would list `isolation-tests`) no longer matches
under `--locked`. The staging deploy builds that image → it would break. Moving the crate under `backend/`
would put claude-qa's suite in claude-backend's area. Decision (Owner: speed): own workspace; CI step below.

## Proposed CI change (claude-devops writes it; claude-security co-signs)
In the `rust` job (it already has the Postgres service and `TEST_DATABASE_ADMIN_URL`), after `cargo test --workspace`:

```yaml
      - name: Isolation suite (T-0041)
        run: cargo test --locked --manifest-path tests/isolation/Cargo.toml
      - name: Isolation suite clippy + fmt
        run: |
          cargo fmt --manifest-path tests/isolation/Cargo.toml --all --check
          cargo clippy --manifest-path tests/isolation/Cargo.toml --all-targets --locked -- -D warnings
```
Also: `supply-chain` path filter → add `tests/isolation/Cargo.toml|tests/isolation/Cargo.lock`, and run
cargo-deny on that lockfile too (it is a second dependency graph, same pins as backend today).
`ci-gate` must require the step (I-CI-1). Measured local runtime on a loaded dev machine: see card Evidence.

## Status — READY for claude-devops (2026-12-10)
claude-security **co-signed with amendments** on PR #191 (comment "claude-security review — PR #191"). The
CI card must include all five; items 1 and 2 are required, 3–5 as stated:

1. **Docs-only bypass — blocking.** The `changes` filter treats every `*.md` as docs, but
   `backend/crates/db/SYSTEM_FUNCTIONS.md` is a build/test input (`include_str!` in this suite's
   `src/catalog.rs` and in `backend/crates/db/tests/catalog.rs`). A PR touching only that file must run the
   `rust` job (classify it non-docs) — otherwise the definer closed world (I-COV-3) is not checked. Also fix the
   ci.yml comment that says "no build input is markdown". Add a check-of-the-check: a test PR/dispatch that
   changes only SYSTEM_FUNCTIONS.md shows `heavy=true`.
2. **Cache:** add `tests/isolation -> target` to `Swatinem/rust-cache` `workspaces` (otherwise sqlx/tokio
   rebuild cold every run).
3. **Timeout:** `rust` is `timeout-minutes: 15`; a second cold workspace makes that tight. Measure on the first
   CI run; raise (e.g. 25) or split into its own job (same Postgres service, `needs: changes`, required in
   `ci-gate`).
4. **cargo-deny** on `tests/isolation/Cargo.toml` with the same `deny.toml`; supply-chain trigger filter
   `tests/isolation/Cargo.toml|tests/isolation/Cargo.lock`.
5. Keep the order: the isolation step runs even when it is the only change (`tests/**` is non-docs →
   `heavy=true`, confirmed by claude-security).

Local runtime for sizing (own PG 17.6, Windows dev box, warm build): coverage 37 s, sql_layer 46 s,
pool_leak 8 s, catalog_hardening 8 s, role_canary 4 s, static_scan 1 s → ~105 s of tests (38 tests) + build.
Reviewers of the CI card: claude-devops writes, claude-security + claude-qa review.

## Acceptance
- A PR that breaks isolation (e.g. a policy `USING (true)`) is red in CI through this step.
- The step runs on every non-docs PR and every push to main (like `rust`), **and** on a PR that changes only
  `backend/crates/db/SYSTEM_FUNCTIONS.md`.
- The isolation workspace is cached; cargo-deny covers its lockfile; `ci-gate` requires the step.
