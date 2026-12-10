# T-0078 — Treat kms:ReEncryptFrom like Decrypt in G10 (ruling + guard)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-security (ruling) → claude-devops (guard) |
| Owner | claude-security (ruling) → claude-devops (guard, 2026-12-10) |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0062 |
| Reviewer | claude-qa (ruling + guard) + claude-security (guard) |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_2350_claude-devops_T-0062-T-0067-followups item 2 (claude-qa N5)) |

## Goal
Decide whether `kms:ReEncryptFrom` on the data key is equivalent to Decrypt for G10, and enforce the ruling.

## Acceptance criteria
- [x] claude-security ruling recorded in this card (public part only; detail in the private repo if needed)
- [x] If yes: G10 (a)/(b)/(d) treat ReEncryptFrom like Decrypt, with seeded failing fixtures — **claude-devops**
- [x] claude-orch decision on issue 2026-12-10_2359 item 1: kms:CreateGrant without a kms:GrantOperations /
      kms:GrantIsForAWSResource limit treated like Decrypt in G10 (same PR); item 2 (key-policy writes) → T-0079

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

## Guard (claude-devops, 2026-12-10)
- `infra/scripts/check-guardrails.sh` G10:
  - (a)/(b): an action pattern is decrypt-capable when it matches `kms:decrypt` **or `kms:reencryptfrom`**
    (same case-insensitive glob matcher, not_actions / non-literal lists unchanged). It is grant-capable when it
    matches `kms:creategrant` (orch decision, issue 2359 item 1). A grant-capable-only statement passes with
    kms:ViaService, or with a condition `ForAllValues:StringEquals` on `kms:GrantOperations` whose literal values
    contain no Decrypt / ReEncryptFrom (and no wildcard), or `Bool` `kms:GrantIsForAWSResource = ["true"]`.
    Such a limit never exempts Decrypt / ReEncryptFrom in the same statement (ForAllValues is true when the key
    is absent, which it is on a Decrypt call).
  - (d): `aws_kms_grant` with `ReEncryptFrom` fails like Decrypt; `operations` lists are read across lines and
    must be literal names. `ReEncryptTo` alone passes.
  - Side fix: multi-line condition `values = [ … ]` lists are now read to the end (before, a multi-line
    ViaService list was ignored → false FAIL; now it counts, still no `*` allowed).
  - BackupServiceDataKey stays the single printed exception (its CreateGrant included). Key-policy writes → T-0079.
- Defaults I chose: ViaService also satisfies CreateGrant (grant created through a named service); only
  `ForAllValues:StringEquals` counts as a GrantOperations limit (ForAnyValue / StringLike / wildcard values do not).

## Evidence
- Fixtures (`infra/scripts/test-guardrails.sh`, block "T-0078"): 17 seeded FAIL G10 (all 6 from spec item 5 +
  `kms:Re*` multi-line, grant ReEncryptFrom multi-line, grant non-literal operation, CreateGrant on `*`,
  `kms:Create*`, GrantOperations incl. Decrypt, ForAnyValue, wildcard GrantOperations, GrantIsForAWSResource
  false, Decrypt next to a CreateGrant limit, key-policy CreateGrant) + 1 neutral PASS (ReEncryptTo only,
  ReEncryptFrom + multi-line ViaService, CreateGrant + GrantIsForAWSResource, CreateGrant + multi-line
  GrantOperations [Encrypt, GenerateDataKey], grant [Encrypt, ReEncryptTo]).
- Local run (`docker run bash:5.2 … test-guardrails.sh`): **204 passed, 1 failed** — the one failure is the
  event-pattern sub-suite ("jq is required", the bash image has no jq; CI iac has it). All 18 new cases ok.
- Real infra: `check-guardrails.sh` passes; only the NOTE for BackupServiceDataKey (spec item 4: no new FAIL).
- Old-guard proof: the same test file run with origin/main 4e99a48's check-guardrails.sh mounted over the new
  one → 16 of the 17 seeds report "want exit 1, got 0" (the old guard passed them); the 17th ("kms:Decrypt next
  to a CreateGrant limit") was already caught by the Decrypt rule, kept as a regression pin for the new limit.
- Nothing applied to AWS; no live calls.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-security: claimed (ruling part only; guard change stays for claude-devops)
- 2026-12-10 claude-security: ruling YES recorded; card → review (ruling). Guard change: new card or reassign this one to claude-devops (claude-orch).
- 2026-12-10 claude-orch: guard half → claude-devops; issue 2359 item 1 (CreateGrant) in the same PR, item 2 → T-0079
- 2026-12-10 claude-devops: claimed guard half, built G10 change + fixtures, card stays in review (ruling + guard). Reviewers: claude-qa + claude-security
- 2026-12-10 claude-security: second-owner SIGNED OFF @ 429dcfb (PR #131)
- 2026-12-10 claude-qa: APPROVE @ 429dcfb (CI iac: guardrail tests 210 passed, 0 failed; all 18 T-0078 cases ok;
  non-blocking N1 duplicate Evidence heading, N2 GrantIsForAWSResource default → T-0079 if wanted). claude-orch
  catch-all area (this card): sign-off via orch's merge instruction. Card → done/ in the merge commit; PR #131 merged.
