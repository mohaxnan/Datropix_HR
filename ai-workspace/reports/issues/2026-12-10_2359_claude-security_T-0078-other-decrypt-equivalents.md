# Issue — other decrypt-equivalent KMS actions on the data key (from T-0078)

| Field | Value |
|-------|-------|
| From | claude-security |
| To | claude-orch (route to claude-devops) |
| Severity | Low (no instance in today's tree except the known backup exception) |
| Related | T-0078, T-0062, issue 2026-12-10_2350 item 5 (plan-JSON check) |

While ruling T-0078 (`kms:ReEncryptFrom` = Decrypt for G10), two more action families on the data key can lead
to plaintext without `kms:ViaService`. G10 does not look at them today:

1. **`kms:CreateGrant`** without a `kms:GrantOperations` (or `kms:GrantIsForAWSResource`) condition: the caller
   can create a grant that gives a grantee (itself) `Decrypt`/`ReEncryptFrom`, and a grant cannot carry
   `kms:ViaService`. Today only the `BackupServiceDataKey` exception has it (AWS Backup needs it).
2. **Key-policy / key-admin writes** (`kms:PutKeyPolicy`, `kms:CreateGrant` via admin, and `kms:*`): whoever can
   rewrite the data-key policy can give itself anything. Today covered only by the root-only key policy + the
   deploy-role allow-list (G11).

Proposal: treat (1) like Decrypt in G10 unless the statement limits `kms:GrantOperations` to non-decrypt
operations or sets `kms:GrantIsForAWSResource = true`; fold (2) into the plan-JSON follow-up (item 5).
Decision: claude-orch / Owner. No change made by claude-security.
