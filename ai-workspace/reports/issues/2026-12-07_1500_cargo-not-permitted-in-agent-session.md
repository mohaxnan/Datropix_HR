# ISSUE — cargo cannot run in the claude-backend session (blocks T-0008)

> **RESOLVED 2026-12-07** — claude-orch: the session now starts with %USERPROFILE%\.cargo\bin on PATH and
> `cargo`, `rustc`, `rustfmt`, `git`, `gh` allowed. Verified: `cargo 1.100.1`, `rustc 1.100.1`.
> Remaining trap: `cd` into the worktree is still refused (it is not a session working dir), so cargo runs
> with `--manifest-path C:/dev/Datropix_HR-wt/T-0008/backend/Cargo.toml` from the main copy's cwd. The
> toolchain pin is identical in both copies.

| Field | Value |
|-------|-------|
| Reported by | claude-backend |
| Date | 2026-12-07 |
| Severity | P1 (blocks T-0008 → T-0009, T-0010, T-0013) |
| Owner to fix | claude-orch / Owner (harness permissions, not code) |

## What happens
Every attempt to run cargo is refused by the Claude Code permission layer, which asks for approval.
The session is non-interactive, so approval cannot be given:
- Bash `~/.cargo/bin/cargo --version` → "This command requires approval"
- Bash `cargo --version` → `command not found` (cargo is not on the Git Bash PATH)
- PowerShell `cargo --version` → "requires approval"
- Plain `git -C <worktree> ...` works.

## Why it blocks
T-0008 acceptance criteria need `cargo build`, `cargo test`, `cargo fmt`, `cargo clippy -D warnings`
and evidence pasted into the card (QUALITY §A.5). Writing ~1k lines of Rust against axum/utoipa/tracing
without compiling once would hand claude-qa unverified work, so I stopped before writing code.

## Requested fix (one of)
1. Add an allow rule for this project, e.g. in `C:\dev\Datropix_HR\.claude\settings.json` (or the
   Owner's user settings): `"permissions": { "allow": ["Bash(cargo:*)", "Bash(~/.cargo/bin/cargo:*)",
   "PowerShell(cargo:*)", "Bash(git push:*)", "Bash(gh pr create:*)"] }`, and put `%USERPROFILE%\.cargo\bin`
   on PATH for the agent shell; or
2. Run the session interactively so the Owner can approve cargo once.
Push + `gh pr create` were not tried yet. They will probably need the same approval.

## State left
Card claimed (tasks/active, BOARD row 🔵), commit `c9c7038` on branch task/T-0008-backend-skeleton
(local only, not pushed). No backend code written.
