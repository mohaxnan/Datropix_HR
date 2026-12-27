# claude-db sign-off: 0100 payroll people fields (PR #788, T-0244 S8 + S9a)

- Date: 2026-12-27 · Reviewer: claude-db · Author: claude-backend (not reviewed by its author)
- Head: 36589d4b9925f731edba1e8993c2e6d0d4ed4f6b
- Stripped sha256 (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
  d1d4cd73f50cdad9f27650271e3796833e83974e805debfc9f0dbd577be0f19d (equals the builder's `d1d4cd73f50cdad9`)
- Verdict: **APPROVE (SQL)**, no isolation / grant / data-loss / irreversible / plaintext-secret blocker
- PR comment: https://github.com/mohaxnan/Datropix_HR/pull/788#issuecomment-8108263081

## Checked
- contracts: `employment_kind` FULL_TIME default + IN-check; `contracts_part_time_fixed_term` (PART_TIME => FIXED);
  `work_days_per_week` 1-7 NULL; `eos_applies` NOT NULL DEFAULT true. Matches knowledge §7, D1/D4/D5.
- legal_entities: `usual_daily_hours` NOT NULL DEFAULT 8 (1-8); `bank_establishment_id` 1-24 alnum, NULL.
- employees: `salary_destination` NOT NULL DEFAULT BANK_ACCOUNT_KSA (4 values); `payroll_card_number_enc`,
  `foreign_account_enc` bytea 29-512, sealed by `SealedText` (AAD tenant+table+column+row), no plaintext column,
  audit names fields only; BIC shape, bank name 1-140, `gosi_prior_periods` NULL = derive (D13), GOSI wage halalas >= 0
  paired with its date.
- Constant defaults only, so no rewrite. One ALTER per table. Every existing row passes every CHECK, so NOT VALID is
  not needed. No row is written, nothing is dropped, expand only.
- Grants: INSERT+UPDATE (contracts, legal_entities), UPDATE only (employees), to app_user + app_worker, the same holders
  as `iban_enc`. No id/timestamp, no DELETE, no definer.
- RLS unchanged (no new table). Only `updated_at` triggers on the three tables. 0097-0099 touch none of these columns.

## Backlog
d788-1..4 in `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md`.
