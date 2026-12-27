# AREA — backend/crates/tenancy (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (+ claude-security for permission/audit changes) ·
bible: architecture/module-boundaries.md (layer 1), specs/platform-core.md, ADR-0002 (RLS), T-0040 threat model §3.
Human intro: [README.md](README.md).

## 1. Purpose
Company profile, legal entities, typed company settings and feature flags of one tenant.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `current_settings`, `CompanySettings` | `src/settings.rs` | typed spec §7 values, defaults filled in, no permission check (module-to-module) |
| `is_enabled`, `FLAGS` | `src/flags.rs` | row (PLAN / TENANT) → default in `FLAGS` → off |
| `SETTINGS` registry, `list_settings`, `update_settings` | `src/settings.rs` | key list, types, defaults, value checks, cross-key rules |
| `get_profile`, `update_profile` | `src/profile.rs` | display names = settings keys `company.*` (T-0090 D9) |
| `legal_entities::{list, get, create, update}` | `src/legal_entities.rs` | no delete (status INACTIVE); IBAN read-only (last 4) |
| `legal_entities::{set_payroll_iban, payroll_iban}` | `src/legal_entities.rs` | T-0116 q788-2: the payroll IBAN is written only by its own door (sealed with the tenant keyring: `secrets` crate, ADR-0013; audited as recorded yes / no) and opened only for the WPS bank file header; `update` never touches it |
| permission codes | `src/lib.rs` | `platform.company.read/update`, `platform.settings.read/update` |

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Every API service checks its permission before reading or validating anything | `tests/tenancy_db.rs::deny_all_refuses_every_service_before_touching_data` |
| 2 | Every mutation writes its audit event in the same transaction; a failed audit insert rolls the mutation back (T-0040 AC-A2) | `tests/tenancy_db.rs::a_failed_audit_insert_rolls_the_mutation_back` |
| 3 | One company never sees or changes another's rows (RLS + `tenant_id` filter); per-company UNN uniqueness | `tests/tenancy_db.rs::one_company_never_sees_or_changes_another_companys_data` |
| 4 | Settings: only known keys, typed and range-checked, all-or-nothing; a stored row always differs from the default | `src/settings.rs::tests::*`, `tests/tenancy_db.rs::settings_have_defaults_and_updates_are_typed_validated_and_audited` |
| 5 | No tenant API writes feature flags (a tenant can never set a PLAN row, security N2) | manual check: `src/flags.rs` has no INSERT/UPDATE |
| 6 | Legal-entity validation mirrors the table CHECKs (field errors, never a 500); IBAN never in audit values | `src/legal_entities.rs::tests::*`, `tests/tenancy_db.rs::legal_entities_crud_pagination_conflict_and_audit` |
| 7 | SQL text carries no values | `backend/crates/db/tests/sql_text_scan.rs` |

## 4. How to change safely
- New setting: add a `SettingDef` (key `group.name`, lower_snake), a default that passes its own check, the
  contract description of `updateCompanySettings`, and a test row in `settings::tests::value_checks`.
- Changing a setting's TYPE needs a new `schema_version` (the row's `value_type` is fixed once written).
- New flag: add it to `FLAGS` with its default; flags are read-only here.
- New writable legal-entity field: migration first (claude-db), then `LegalEntityInput`/`LegalEntity`, validation,
  contract, tests. The payroll IBAN needs the ADR-0013 crypto (secrets module) before it becomes writable.

## 5. Guarding tests
`cargo test -p tenancy` (unit + `tests/tenancy_db.rs`, needs the local/CI Postgres of `db::testing`),
`cargo test -p api --test tenancy_api`, `npm --prefix contracts/tools run check`.
