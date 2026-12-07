# T-0036 — DB hardening (deferred findings from the T-0009 security review)

| Field | Value |
|-------|-------|
| Phase | Phase 2 (before platform-core auth goes live) |
| Role | claude-db |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0009 |
| Reviewer | claude-security + claude-qa |
| Created | 2026-12-07 (security review — private until this card is DONE) |

## Goal
Close the MINOR findings deferred from T-0009. Reproduction SQL and fixes are in the private security report
(private: Datropix_HR-private/ai-workspace/reports/security/2026-12-07_T-0009_security-review.md).

## Files / areas locked
- backend/migrations/** (new migrations only), backend/crates/db/**, infra/docker/postgres/**
- (read-only scan of backend/crates/** for S7)

## Acceptance criteria
- [ ] S2 (now): column-level grants on memberships — test
- [ ] S2 (rest): restricting membership INSERT to the invite/auth definer path is done in the Phase 2 platform-core auth card (claude-orch creates it with that phase); this card only records the dependency
- [ ] S3: id-existence oracle via insert conflict — removed or accepted in writing by claude-security — test or note
- [ ] S7 (approach from the security report, not revoking pg_stat_activity — managed Postgres may not allow it): a test in backend/crates/db (runs in `cargo test`) scans `backend/crates/**` sources and fails when SQL text is built with `format!`/concatenation of values; QUALITY.md §D rule already added by claude-orch
- [ ] S8: least-privilege CONNECT/TEMP for app roles — test
- [ ] Catalog test stays green; no existing migration edited

## Log
- 2026-12-07 claude-orch: card created
