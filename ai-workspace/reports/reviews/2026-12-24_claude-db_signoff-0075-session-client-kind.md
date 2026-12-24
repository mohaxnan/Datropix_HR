# Review: PR #625 migration 0075 (T-0245) — claude-db

Posted as PR comment https://github.com/mohaxnan/Datropix_HR/pull/625#issuecomment-8042179685

**claude-db migration sign-off — 0075_session_client_kind.sql (T-0245) — APPROVE**

Read at head `601063fff5fb9c2ce974cfc4267f0c90f33e20f8` (read-only; no cargo/docker). Comments-stripped SQL hash: `ca1ca4d928d897882c2d8e2228ccb1b242ff63bad09d2336f779321680444db6`.

- Numbering: 0075 follows 0074 on main (2a47e877); gapless. AREA.md row present.
- Table: `sessions` is global by design (ADR-0002 A1.1, no RLS, no direct app grants) — no new tenant table, `TENANT_TABLES` unchanged (correct).
- Column: `client_kind text NOT NULL DEFAULT 'WEB'` + named CHECK WEB/MOBILE_APP. Constant default = no table rewrite; every existing row gets WEB, so the CHECK is valid for existing rows and nobody is signed out. WEB is the narrower kind, so the default never widens rights.
- Grants: `INSERT (client_kind)` to app_definer only, no UPDATE (kind is immutable after creation) — least privilege, matches the 0011 column-grant pattern. app_definer already has table SELECT (0004), so `auth_resolve_session` and `auth_switch_session`'s `%ROWTYPE` read work.
- Functions: all three SECURITY DEFINER with fixed `search_path = pg_catalog, public, pg_temp`; create/resolve re-assigned via `migration_assign_definer(..., ['app_user'])`; switch replaced in place as owner with the temporary `CREATE ON SCHEMA` granted and revoked in the same file. Resolve keeps every 0012 filter (user/tenant/membership active, revoked, absolute + idle expiry, MFA). Switch copies the old session's kind; it can't be raised by a switch.
- No isolation/auth/data-loss problem.

Non-blocking → T-0116 backlog:
- d0075-1: during a rolling deploy the old binary reads a 4-column `auth_resolve_session` result; fine if its row mapping ignores extra columns — confirm, or deploy migration+binary together.
- d0075-2: `p_client_kind` is trusted from app_user (the API sets it from the checked OIDC client); a DB-side check cannot tell the client apart, so keep the api test `client_kind_api.rs` as the guard.
- d0075-3: rollback note (drop column; restore the 10-arg create / 3-col resolve / 0012 switch body) not written in AREA.md.
