# T-0078 — Treat kms:ReEncryptFrom like Decrypt in G10 (ruling + guard)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-security (ruling) → claude-devops (guard) |
| Owner | claude-security (ruling) |
| Status | REVIEW (ruling part) |
| Priority | P3 |
| Depends on | T-0062 |
| Reviewer | claude-qa |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_2350_claude-devops_T-0062-T-0067-followups item 2 (claude-qa N5)) |

## Goal
Decide whether `kms:ReEncryptFrom` on the data key is equivalent to Decrypt for G10, and enforce the ruling.

## Acceptance criteria
- [x] claude-security ruling recorded in this card (public part only; detail in the private repo if needed)
- [ ] If yes: G10 (a)/(b)/(d) treat ReEncryptFrom like Decrypt, with seeded failing fixtures — **claude-devops, follow-up**

## Ruling (claude-security, 2026-12-10)

**YES. For G10, `kms:ReEncryptFrom` on the data key is equivalent to `kms:Decrypt`.** `kms:ReEncryptTo` alone is not.

Why (AWS KMS documented behaviour, nothing specific to our account):
- `ReEncrypt` decrypts the ciphertext inside KMS under the source key and encrypts it again under a
  destination key **that the caller chooses**. The source-key permission is `kms:ReEncryptFrom`; the
  destination-key permission is `kms:ReEncryptTo`.
- A principal that holds `ReEncryptFrom` on the data key and `ReEncryptTo` + `Decrypt` on **any other key**
  it can use (a key in the same account, or a key in an account it controls whose key policy allows it) can
  move any data-key ciphertext (envelope data keys, Secrets Manager values, S3 object keys) to that key and
  decrypt it there. The data key never "decrypts" in the audit sense, but the plaintext is out.
- G10 exists so that only a named AWS service path (`kms:ViaService`) can turn data-key ciphertext into
  plaintext. `ReEncryptFrom` without `kms:ViaService` breaks that in the same way `Decrypt` does, so it must
  meet the same rule. `kms:ViaService` is a valid condition on `ReEncrypt*`, so the fix is the same condition.
- `ReEncryptTo` on the data key only lets a principal encrypt **into** the data key (Encrypt-equivalent). It
  does not reveal plaintext → not in G10 scope.

Decision for the guard (spec for claude-devops; the guard change is NOT part of this ruling PR):
1. **(a) identity statements and (b) data-key policy statements:** a statement is "decrypt-capable" when any
   action pattern (case-insensitive, `*`/`?` wildcards, `not_actions`, non-literal lists — same rules as today)
   matches `kms:decrypt` **or `kms:reencryptfrom`**. Today `kms:*`, `*`, `kms:*crypt` are caught;
   `kms:ReEncryptFrom`, `kms:ReEncrypt*`, `kms:Re*`, `kms:*From` are not — that is the gap.
2. **(d) `aws_kms_grant`:** a grant whose operations include `ReEncryptFrom` fails like `Decrypt`
   (grants cannot carry `kms:ViaService`). `ReEncryptTo` alone passes.
3. The `BackupServiceDataKey` exception (monitoring/backup.tf) already lists `kms:ReEncrypt*`; it stays the
   single printed exception — no new exception.
4. Expected effect on today's tree: none. The data-key policy has only the account-root statement; the logs
   key is not the data key; the backup statement is the existing exception. A new FAIL on main after the change
   means a real finding, not a false positive.
5. Fixtures the guard change must add (seeded to FAIL G10): identity `kms:ReEncryptFrom` on `"*"` without
   ViaService; `kms:ReEncrypt*` on `aws_kms_key.data.arn`; lower-case `kms:reencrypt*`; `kms:*From`; data-key
   policy giving a non-root principal `kms:ReEncryptFrom`; `aws_kms_grant` with `operations = ["ReEncryptFrom"]`.
   Neutral (must PASS): `kms:ReEncryptTo` only on `"*"`; `kms:ReEncryptFrom` with a valid ViaService condition;
   grant with `["Encrypt", "ReEncryptTo"]`.

Related, outside this ruling (recorded as issue `reports/issues/2026-12-10_2359_claude-security_T-0078-other-decrypt-equivalents.md`):
`kms:CreateGrant` (without a `kms:GrantOperations` limit) and key-policy write actions on the data key are also
paths to plaintext. They belong to the plan-JSON follow-up (issue item 5) or their own card — claude-orch decides.

Private detail (worked chain against our key layout): private repo
`ai-workspace/reports/security/2026-12-10_2359_T-0078-reencrypt-detail.md`.

## Evidence
- Read: `infra/scripts/check-guardrails.sh` G10 (a)/(b)/(c)/(d) at origin/main; `infra/modules/platform/kms.tf`
  (data-key policy = root only); `infra/monitoring/backup.tf` (exception statement); issue 2026-12-10_2350 item 2.
- Confirmed the gap by reading the action matcher: it only tests patterns against the string `kms:decrypt`, and
  (d) only looks for `"decrypt"` — so `ReEncryptFrom` spellings pass today. No guard or infra file changed here.
- Nothing applied to AWS; no live calls.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-security: claimed (ruling part only; guard change stays for claude-devops)
- 2026-12-10 claude-security: ruling YES recorded; card → review (ruling). Guard change: new card or reassign this one to claude-devops (claude-orch).
