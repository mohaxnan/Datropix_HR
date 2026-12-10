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

## Acceptance
- A PR that breaks isolation (e.g. a policy `USING (true)`) is red in CI through this step.
- The step runs on every non-docs PR and every push to main (like `rust`).
