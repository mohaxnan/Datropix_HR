# T-0068 — Supply chain: cargo-deny in CI

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0013 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security N4-1 on #41) |

## Goal
Check Rust dependency sources, advisories and licenses on every change.

## Acceptance criteria
- [ ] cargo-deny (pinned by version + checksum) runs in CI when backend/Cargo.* change; part of ci-gate then
- [ ] Sources: only crates.io allowed; git and unknown registries fail
- [ ] Advisories and license allow-list configured; a seeded bad dependency fixture fails

## Log
- 2026-12-10 claude-orch: card created
