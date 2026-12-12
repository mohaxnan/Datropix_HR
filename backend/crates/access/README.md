# access — layer 1: permissions, roles, data scopes

Purpose: answer "may this caller do this, on which data?" in the service layer (spec platform-core §2, §6). Card T-0094.

## Public interface
| Item | Where | Notes |
|------|-------|-------|
| `Principal`, `Permission`, `Caller` | `src/lib.rs` | `caller.require(tx, P)` = permission over the whole company (scope ALL); `caller.require_for(tx, P, &Target)` = `require(permission, scope)`; `caller.grants(tx, P)` for list filtering |
| `AccessControl` trait, `RoleAccess`, `DenyAll` | `src/lib.rs`, `src/check.rs` | `grants(tx, principal, P)` → every scope the caller holds P under; `RoleAccess` reads `membership_roles` → `roles` → `role_permissions` in the caller's tenant transaction (active membership of the same user only); empty = denied |
| `DataScope`, `ScopeKind`, `Target`, `Subject`, `Grants` | `src/scope.rs` | ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF; the owning module describes the target (`Subject`), this crate alone decides coverage |
| `PermissionDef`, `DefaultRole`, `Registry` | `src/registry.rs` | each crate exports `PERMISSIONS: &[PermissionDef]` (code, description, default roles; OWNER implicit); the api lists the modules in `PERMISSION_REGISTRY` |
| `roles::{list_permissions, list_roles, assign_role, unassign_role, ensure_can_grant, sync_system_roles}` | `src/roles.rs` | escalation rules (AC-I1), last-owner rule, audit + security alert via `ChangeLog` |
| `users::list_members` | `src/users.rs` | memberships + roles, keyset paginated |
| `GrantReach`, `DataScope::narrow`, `Area`, `EffectiveScope` | `src/scope.rs` | T-0145: reach per grant (SELF / TEAM / ASSIGNED); effective scope = `assignment.narrow(reach)` (`TeamIn` / `OwnSelfIn` an area), union over roles. Applied inside `RoleAccess`, so every module's `covers` / `has_all` / `people::insights::scope_of` narrows with no change |
| `catalog::{meta, group, accepts, RoleTemplate}` | `src/catalog.rs` | editor metadata per code (group, scoped, sensitive, requires) + starter templates. `scoped` only where the module checks per person; unknown code = not scoped + sensitive |
| `editor::{create_role, update_role, replace_grants, restore_defaults, delete_role}` | `src/editor.rs` | T-0145 rules: `platform.role.manage`; NOT_HELD (add / widen only codes held at ALL); SELF_ESCALATION; owner read-only; STALE_VERSION; NOT_SCOPED; audited before/after + `security_alert.role.sensitive_grant`; refusals → `security_alert.role.denied` |
| `effective::{effective_permissions, holders, export_holders, preview_assignment}`, `roles::{get_role, change_scope}` | `src/effective.rs`, `src/roles.rs` | "what can this user do / why", "who can", CSV (audited), assignment dry run (people counts in the api), atomic scope change |
| `ChangeLog`, `AccessChange`, `AccessAction`, `AccessDenial`, `DenialReason` | `src/change_log.rs` | audit port; `audit::AccessChangeLog` implements it (audit depends on access); `record_denial` for refused changes (T-0107) |
| `testing::*` (feature `test-util`) | `src/testing.rs` | catalog seeding, tenant with default roles, members with roles, `CollectingLog` (changes + denials) |

## Default policy (reviewed table: `bins/api/tests/permission_matrix.rs`)
| Code | OWNER | HR_ADMIN | HR_OFFICER | MANAGER | EMPLOYEE |
|------|:-:|:-:|:-:|:-:|:-:|
| platform.company.read | ✓ | ✓ | ✓ | | |
| platform.company.update | ✓ | ✓ | | | |
| platform.settings.read | ✓ | ✓ | ✓ | | |
| platform.settings.update | ✓ | | | | |
| platform.audit.read | ✓ | ✓ | | | |
| platform.role.read | ✓ | ✓ | | | |
| platform.role.assign | ✓ | | | | |
| platform.role.manage | ✓ | | | | |
| platform.user.read | ✓ | ✓ | | | |

MANAGER and EMPLOYEE get their codes with the HR modules (Phase 4+). PLATFORM_ADMIN is not a tenant role: it has no
membership, so it holds nothing in any tenant.

## Rules
- Nobody grants or removes more than they hold (every permission of the role under a covering scope); OWNER only by
  OWNER; the last active OWNER cannot be removed; ORG_UNIT covers the unit and its sub-units (T-0145).
- Every role change writes its audit row and a `security_alert.*` row in the same transaction.
- Every REFUSED assignment change (403 missing permission / owner-only / escalation, 409 last owner) writes a
  `security_alert.role_assignment.denied` row (outcome `denied`, reason code) in its own transaction that commits
  although the request fails; `audit::AccessChangeLog` rate-limits it per (tenant, actor) (T-0107). 400/404 are not
  recorded.
- A role whose permissions GROW gives its holders the new codes on their next request. The editor (T-0145) checks the
  edit itself: every added or widened code held by the editor at ALL, never on a role he holds; audited, sensitive
  additions alert. `sync_system_roles` (a release) leaves `customized` default roles alone (D6).
- New module: add `PERMISSIONS` to the crate, list it in `PERMISSION_REGISTRY`, add the catalog rows by migration
  (claude-db), extend the matrix table.

Must NOT go here: UI-only checks, HTTP types, other modules' tables.
