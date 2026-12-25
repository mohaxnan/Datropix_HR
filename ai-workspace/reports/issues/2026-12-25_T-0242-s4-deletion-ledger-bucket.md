# Issue: the deletion-ledger bucket and its restore replay are not built (T-0242 S4, security S4-2)

- Raised by: claude-backend, 2026-12-25, PR #632
- For: claude-devops (infra), claude-orch
- Context: ADR-0013 A1.8 and A2 put deletion-ledger entries in an append-only, Object-Lock bucket outside the database, and replay them after any restore.
- What exists now:
  - The `privacy::ledger::DeletionLedger` port.
  - The retention job writes an intent before each delete and the outcome after commit. The test `MemoryLedger` checks every deleted id.
  - In the binaries, `LogLedger` writes the same entries as structured log events: ids only, no personal data.
- What is missing:
  - The bucket and its writer: an S3 Object Lock adapter for the port.
  - The restore drill step that replays the ledger, so that a restored backup does not bring deleted coordinates back. This path, `infra/monitoring/restore-drill/**`, is owned by claude-devops.
- Until then: positions are deleted for real, but a restore from a backup taken before a purge would bring them back, and the log is the only record of what to delete again.
