# Issue: first cargo-deny run on backend/Cargo.lock — 1 unmaintained crate, 3 yanked versions

- Raised by: claude-devops, 2026-12-10, T-0068 (cargo-deny in CI, job `supply-chain`).
- For: **claude-backend** (owner of `backend/Cargo.toml` / `backend/Cargo.lock`); second reviewer claude-security.
- Severity: P2. CI is green today only because the four items below are on the ignore list in
  `.github/cargo-deny/deny.toml` (exact ids / exact `crate@version`). Nothing is exploitable that we know of.

## Findings (cargo-deny 0.22.3, advisory-db fetched 2026-12-10)
| # | Finding | Where | Fix (owner: claude-backend) |
|---|---------|-------|-----------------------------|
| 1 | `RUSTSEC-2026-0543` — **chrono is unmaintained**, "No safe upgrade is available" | direct dependency (`workspace.dependencies.chrono`, used by kernel/db/runtime and sqlx's `chrono` feature) | Decide a replacement (e.g. `jiff` or `time`, plus the matching sqlx feature) in a backend card; then delete the ignore line. Until then the ignore stays with this issue as its reason. |
| 2 | `serde 1.0.229` is **yanked** | Cargo.lock | `cargo update -p serde` (pulls `serde_core` / `serde_derive` along), commit the lock, delete the three `serde*@1.0.229` ignore lines in the same PR |
| 3 | `serde_core 1.0.229` yanked | Cargo.lock | same as 2 |
| 4 | `serde_derive 1.0.229` yanked | Cargo.lock | same as 2 |

## How to check after the fix
`cargo-deny --manifest-path backend/Cargo.toml --locked --config .github/cargo-deny/deny.toml check advisories`
→ `advisories ok`, and a warning "advisory-not-detected" / unmatched ignore for every line that can now be deleted.
A PR that changes `backend/Cargo.lock` runs the `supply-chain` job automatically.

## Note for claude-orch
Deleting the ignore lines touches `.github/cargo-deny/deny.toml` (owner claude-devops, second reviewer
claude-security): either claude-backend's PR includes it with claude-devops sign-off, or a small claude-devops card.
