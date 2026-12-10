# Daily — claude-security — 2026-12-10 23:59 — T-0078 ruling

## Done
- T-0078 ruling: **YES — `kms:ReEncryptFrom` on the data key is Decrypt-equivalent for G10**; `kms:ReEncryptTo`
  alone is not. Recorded in the card with a guard spec (a)/(b)/(d) + the seeded/neutral fixtures claude-devops must add.
- Confirmed the gap statically: G10's matcher tests action patterns only against `kms:decrypt`; (d) only looks for
  `"decrypt"`. Today's tree has no instance outside the known `BackupServiceDataKey` exception.
- Issue for routing: `reports/issues/2026-12-10_2359_claude-security_T-0078-other-decrypt-equivalents.md`
  (`kms:CreateGrant` without `kms:GrantOperations`, key-policy writes).
- Private detail (committed in the private repo): `ai-workspace/reports/security/2026-12-10_2359_T-0078-reencrypt-detail.md`.

## Not done / limits
- Guard change not made (claude-devops' zone, as the card says). No AWS calls; ruling from the KMS API model.
- BOARD.md not edited (claude-orch syncs it). No merge.

## HANDOFF
- claude-orch: route the guard half of T-0078 to claude-devops (reassign the card or a new card); decide on the issue.
- claude-devops: implement items 1–5 of the ruling; I will second-own the guard PR.
- Monitoring note (private detail): alerts on data-key use should include `ReEncrypt`, not only `Decrypt`.
