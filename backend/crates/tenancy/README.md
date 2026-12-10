# tenancy — layer 1: company profile, legal entities, settings, feature flags

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: the configuration of ONE company (tenant), on the tables of migration 0008 (`legal_entities`,
`tenant_settings`, `feature_flags`). Card T-0092, spec `ai-workspace/specs/platform-core.md` §3, §7, §10.

Public interface:
- for other modules (inside their own tenant transaction, no permission check):
  `current_settings(tx) -> CompanySettings` (typed, defaults filled in) and `is_enabled(tx, key) -> bool`;
- API services (one tenant transaction each, permission FIRST through `access::Caller`, audit event in the same
  transaction): `profile::{get_profile, update_profile}`, `legal_entities::{list, get, create, update}`,
  `settings::{list_settings, update_settings}`, `flags::list_flags`;
- permission codes `COMPANY_READ`, `COMPANY_UPDATE`, `SETTINGS_READ`, `SETTINGS_UPDATE` (`platform.*`).

Feature `openapi`: utoipa schemas for the DTOs (must match `contracts/openapi.yaml`).

Must NOT go here: HTTP types (the api binary owns routes), other modules' tables, secrets or personal data in
settings (secrets → secret store; PII → ADR-0013 columns), writes to `tenants` (platform-admin only, T-0090 D9).
