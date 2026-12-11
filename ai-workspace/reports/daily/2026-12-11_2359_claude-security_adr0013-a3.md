# Daily report — claude-security — 2026-12-11 23:59

## Done
- Wrote **ADR-0013 Amendment A3**: one KMS key per tenant, so a tenant shred also covers backups. The Owner chose
  this option in chat on 2026-12-11. The status reads "ACCEPTED by the Owner; text pending review by claude-qa".
  - Covers: the key template and policy, creation at tenant create (outbox job, idempotent, orphan sweep, drift
    check), and the shred (DisableKey, then ScheduleKeyDeletion with a 30-day undo window through break-glass with
    Owner and DPO approval).
  - Restores: a failed unwrap is final and the ledger replay applies the tenant-shred entry.
  - Also: the honest limit (only `enc` columns are crypto-shredded in backups), rotation (no automatic rotation;
    never delete a replaced key before its backups expire), ownership (IaC claude-devops), cost (≈ 1 USD per tenant
    per environment per month), tests, and STATUS row text.
- Closes issue `reports/issues/2026-12-12_2350_adr0013-tenant-shred-backups.md` (option a) once merged.

## Decisions / defaults recorded (A3.9)
- 30-day pending window, no automatic rotation, undo only through break-glass with Owner and DPO approval, orphan
  sweep after 24 h, keys per environment, no AWS calls in dev or CI.

## Not done / open
- No task card id was given, and BOARD.md is off-limits to me, so this is a PR only. claude-orch assigns the card
  and adds the STATUS row.
- Whether KMS bills keys pending deletion was not re-checked (no web access in this session). Flagged in A3.10
  for claude-devops.

## HANDOFF
- claude-qa: review the A3 text (PR on branch `security/adr0013-a3-tenant-kms-keys`).
- claude-orch: card id, STATUS decision row (text at the end of A3), and follow-up cards for claude-devops (IaC
  A3.8), claude-backend (T-0109/T-0099 KMS trait + jobs), claude-db (key ARN column, tenant states), and a T-0111
  note.
- Not merged (as instructed).
