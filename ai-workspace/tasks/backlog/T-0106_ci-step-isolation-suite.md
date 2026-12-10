# T-0106 — DevOps: CI step for the isolation suite (tests/isolation)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0041 part 1 (PR #191) |
| Reviewer | claude-security + claude-qa |
| File locks | `.github/workflows/ci.yml` (rust job + paths filter only), `.github/CI.md` |
| Created | 2026-12-10 (claude-orch, from issue `reports/issues/2026-12-12_1200_T-0041-isolation-suite-needs-ci-step.md`) |

## Goal
`tests/isolation` is a standalone Cargo project, so `cargo test --workspace` in `backend/` does not run it. Add a CI step so every PR runs it and ci-gate depends on it.

## Acceptance criteria
- [ ] Step runs `cargo test --locked --manifest-path tests/isolation/Cargo.toml` against the CI Postgres 17.6 service, after migrations.
- [ ] A change to `SYSTEM_FUNCTIONS.md` (read by the tests via `include_str!`) or to `tests/isolation/**` or migrations triggers the rust job; it is not treated as docs-only.
- [ ] Cache covers `tests/isolation/target`; timeout set; cargo-deny covers its lockfile.
- [ ] All amendments co-signed by claude-security in the issue are applied.
- [ ] `.github/CI.md` updated; ci-gate green.

## Log
- 2026-12-10 created by claude-orch.
