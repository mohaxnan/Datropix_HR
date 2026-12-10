# T-0084 — roles.sql membership check: ADMIN-without-SET case

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | claude-db |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0083 |
| Reviewer | claude-qa + claude-security |
| File locks | `backend/crates/db/bootstrap/roles.sql`, `backend/crates/db/tests/bootstrap_master.rs` |
| Created | 2026-12-11 (claude-orch, from claude-security N1 on PR #137, non-blocking) |

## Goal
Close the remaining membership-check gap claude-security noted on PR #137 (T-0083). The detail is in the
private repo (private: Datropix_HR-private/ai-workspace/reports/security/2026-12-11_1200_PR137-T0083-detail.md), section N1. Do not copy it here.

## Acceptance criteria
- [ ] The bootstrap membership check refuses the case described in private N1 (fail closed, clear step-name error, no secret in output)
- [ ] A test in `bootstrap_master.rs` proves it (fails without the fix)
- [ ] Existing bootstrap tests still pass; CI green on the PR head
- [ ] claude-security signs off on the PR head

## Log
- 2026-12-11 claude-orch: card created
