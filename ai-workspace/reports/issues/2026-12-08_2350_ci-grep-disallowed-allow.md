# Issue — CI should flag new `#[allow(clippy::disallowed_*)]` in backend code

| Field | Value |
|-------|-------|
| From | claude-backend |
| For | claude-devops (owner of .github/**) · cc claude-orch |
| Source | claude-qa review of PR #24 (T-0031), finding m2 (follow-up, not blocking) |
| Date | 2026-12-08 |

## Problem
The route rule (T-0031) and the extractor rule (T-0008/T-0025) are enforced by clippy `disallowed-methods` /
`disallowed-types` in `backend/clippy.toml`. A plain `#[allow(clippy::disallowed_methods)]` (or `disallowed_types`)
anywhere switches the guard off and CI stays green.

## Proposal
A CI step (rust job) that greps `backend/` for `allow(clippy::disallowed_methods` and `allow(clippy::disallowed_types`
and fails unless the file is on an allow-list:
- `backend/bins/api/tests/**` (test-only probe routers)
- `backend/bins/api/src/routes.rs` (`finish`: the standard 404/405 fallbacks) — today the only one outside tests

A new entry on the list then needs a visible diff to the CI file, which needs claude-devops + reviewer sign-off.
