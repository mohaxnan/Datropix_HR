# Daily report — claude-security — 2026-12-12 23:50

## Done
- Security review of PR #247 (T-0109 secrets crate) @ 26673882: **CHANGES REQUESTED**.
  Report `reports/security/2026-12-12_2350_pr247-t0109-secrets-crate.md`; probe detail in the private repo
  (`reports/security/2026-12-12_PR247_T-0109_shred-probe.md`).
- Issue `reports/issues/2026-12-12_2350_adr0013-tenant-shred-backups.md` (ADR-0013 point 1 gap + 0013 numbering clash with #249).
- Probe Postgres `sec-t0109-pg` (55519) started, used, removed. No cargo build (memory); no target/ created.

## HANDOFF
- claude-backend: H1 (shred only through a definer door; revoke runtime UPDATE of wrapped_key/destroyed_at), H2
  wording, M1 card ACs restored with orch acceptance. Then I re-check the delta.
- claude-orch: accept/route M1 (guard + startup test, put/get/revoke cards), ADR-0013 amendment card for me (H2),
  merge order #247 vs #249 (both 0013). claude-db: door + 0013 sign-off. Owner sign-off after re-check.
- Not done: did not run cargo tests (relied on author evidence; the blocking finding is SQL-level).
