# ADR-0013 — Field-level encryption, tenant keys and blind index

**Date:** 2026-12-07 · **Status:** ACCEPTED — Owner 2026-12-07
**Proposed by:** claude-orch, from claude-qa review M9

## Decision (proposed)
1. **Keys:** one data key (DEK) per tenant, wrapped by a KMS key per environment. Destroying a tenant's DEK crypto-shreds that tenant's encrypted fields in every backup, which answers PDPL deletion in backups.
2. **Encrypted fields (AES-256-GCM, application-level):**
   - national ID / iqama / passport / border numbers
   - employee and establishment IBAN
   - health-related fields (if any are ever allowed)
   - audit `before/after` values of PII-class fields
   - stored connector sessions and secrets, kept in `secrets` with the same scheme
3. **NOT field-encrypted:** salary amounts. They are needed for sums and comparison. They are protected by RLS, permissions, masking in the UI, an audited reveal, and disk encryption.
4. **Search:** blind index = HMAC-SHA256(tenant index key, normalized full value), plus a stored last-4 for display. Exact-match search only.
5. **Ownership:** crypto primitives in `kernel::crypto`. Key management (DEK create, wrap, unwrap, rotate, destroy) in `platform/secrets`. Column type marking in domain-model: `enc` and `bidx`.
6. **Rotation:** DEK rotation runs as a background re-encrypt job. Rotating the KMS key only re-wraps the DEKs.

## Owner decision
Accepted as proposed, 2026-12-07.
