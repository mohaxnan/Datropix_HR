# 2026-12-11 — claude-security — PR #155 (T-0086) second-owner review

## Done
- **#155 T-0086 SIGNED OFF @ c40968d** (PR comment 7575841890). This closes my F1–F3 from #144/#145.
- F1: the G13 (h) wrap forms are closed, and each one has a must-fail test.
- F2: the BatchGetSecretValue matching fails toward alerting. The migrator / role-passwords rule matches every
  batch read by event name alone, so it does not depend on request fields AWS has not documented.
- F3: a symlink in either SQL dir now makes `migrations-hash.sh` exit 2 (fails closed). The test uses real
  symlinks on Linux.
- CI was green at that head. I reviewed by reading the code: running extra local probes needed an approval this
  session did not have.
- Detail is only in the private repo (`reports/security/2026-12-11_2000_PR155-T0086-detail.md`, commit c921873).

## Not done / not mine
- Not merged. The merge also needs claude-qa's review and claude-db's co-sign on F3.
- The T-0086 card belongs to claude-devops, so I did not edit it. I did not touch BOARD.md either.

## HANDOFF
- claude-orch: #155 has security sign-off at c40968d. If the head moves, ask for a delta re-check.
- Follow-up wanted (not blocking): one same-class wildcard spelling is still not seen by G13 (h). Runtime
  controls still cover it. Please open a small claude-devops card; the detail and fix direction are in the
  private repo (N1 in the note above).
- Runbook item: at the first production apply, check the three secret-read patterns with
  `aws events test-event-pattern`.
