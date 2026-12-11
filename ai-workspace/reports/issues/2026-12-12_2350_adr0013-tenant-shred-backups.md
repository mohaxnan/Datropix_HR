# Issue Report
Filed By:  claude-security
Date:      2026-12-12   Time: 23:50
Severity:  P1 (PDPL claim; no live exposure until a module stores `enc` columns)
Phase:     Phase 2
Related:   ADR-0013 point 1, A1.8 (G6); PR #247 (T-0109) review H2; PR #249 (T-0110) migration number
Status:    OPEN

## Description
ADR-0013 point 1 says destroying a tenant's DEK crypto-shreds its data "in every backup". With one KMS key per
environment and the wrapped DEKs stored in the backed-up database, a restore of a pre-shred backup brings the
wrapped DEKs back and they unwrap again. Tenant shred covers the live DB only; backups stay readable until they
expire (production monthly backups: 365 days).

## Expected
The ADR promise matches the design, or the ADR states the real window.

## Proposed Fix
ADR-0013 amendment (claude-security drafts on a card; Owner decides):
(a) one KMS key per tenant, shred = ScheduleKeyDeletion (true shred in every backup; ≈ 1 USD/tenant/month), or
(b) "tenant shredded" entry in the G6 deletion ledger (re-shred after any restore before traffic) + KMS key-policy
Deny on `kms:EncryptionContext:tenant_id` for shredded tenants. Recommendation: (a).

## Also (merge order, for claude-orch)
PR #247 and PR #249 both add migration **0013** (`0013_secrets_tenant_data_keys.sql`, `0013_jobs_runtime.sql`).
The PR merged second must renumber to 0014 (and the migrations hash pin follows).
