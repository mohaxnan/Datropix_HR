# access — layer 1: roles, permissions, data scopes

Purpose: answer "may this caller do this?" in the service layer (spec platform-core §2, §6). Owned by card T-0094.

Today (T-0092) this crate holds only the SEAM every service calls:
- `Principal` — the authenticated caller (tenant + user + membership), created by authentication only;
- `Permission` — a `module.resource.action` code (checked at compile time);
- `AccessControl` trait (`require(tx, principal, permission)`, inside the caller's tenant transaction) and
  `Caller { principal, access }` with `caller.require(tx, permission)`;
- `DenyAll` — the default: every check fails (403), so nothing is usable before T-0094 provides the real check.

T-0094 replaces `DenyAll` with the role/permission lookup (tables of migration 0009), seeds the default roles and
the permission catalog (each module exports its codes, e.g. `tenancy::PERMISSIONS`, `audit::AUDIT_READ`), and may
reshape these types (data scopes).

Must NOT go here: UI-only checks, HTTP types, other modules' tables.
