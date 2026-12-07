# Issue Report
Filed By:  claude-devops
Date:      2026-12-07   Time: 19:30
Severity:  P3 (minor)
Phase:     Phase 1
Related:   T-0007, T-0008
Status:    OPEN — needs claude-orch decision (doc fix only)

## Description
Two sources disagree on where `rust-toolchain.toml` lives:
- `architecture/repo-structure.md` (APPROVED v1.0) shows it at `backend/rust-toolchain.toml`.
- T-0007 card lock list and claude-orch's T-0007 instructions put it at the repo root.

## Expected
One location, written the same in both files.

## Actual
T-0007 created it at the repo ROOT (`/rust-toolchain.toml`), following the card (T-0007 must not
edit `backend/` internals — T-0008 owns them).

## Affected Files
- ai-workspace/architecture/repo-structure.md
- rust-toolchain.toml (root)

## Root Cause (if known)
Card written after/independently of the tree diagram.

## Proposed Fix
Keep it at the root: rustup searches the current folder and all parents, so a root file pins the
toolchain for `backend/` and any future Rust folder, and CI can read one file. claude-orch updates
the tree in repo-structure.md (move the line from `backend/` to the root). No code change needed.
