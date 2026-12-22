# Security / privacy review — PR #607 (T-0242 S1, self-punch places, migration 0072)

- Reviewer: claude-security (one round, read-only: `git show` of the head, no cargo build)
- Head reviewed: `5a46dd185125b11d45b54ead32a6cbec96a983a5` (claude-backend is merging main into the branch; a
  merge-only change needs no new security round)
- Migration 0072 signed by claude-db (`reviews/2026-12-22_claude-db_signoff-0072-punch-places.md`, stripped hash
  395d98703b323c02); I read the SQL as it is at this head.
- **Verdict: APPROVED. No blocker** (isolation, auth, data loss). Non-blocking items → T-0116 backlog (s607-1..7).

## What I checked

### Tenant isolation (DB)
- 4 new tables (`time_punch_positions`, `time_punch_location_groups`, `…_group_items`, `time_punch_policy_overrides`):
  RLS ENABLE + FORCE, `tenant_isolation` USING + WITH CHECK on `app.tenant_id` with NULLIF (missing context = no rows).
- Every FK is composite `(tenant_id, …)`: punch → work location, position → punch, item → group / location,
  override → employee / policy / membership. A row can never point into another tenant.
- Column grants only: positions INSERT/SELECT/DELETE, no UPDATE; `tenant_id` not updatable anywhere.
- Isolation suite: all 4 tables in the registry, 6 FK probes (one per new composite FK) — covers the FK oracle.

### Permission checks (13 endpoints)
| Endpoint | Check | Result |
|---|---|---|
| PUT / DELETE `/v1/people/work-locations/{id}/fence` | `ctx.begin(EMPLOYEE_WRITE)` → `require` = scope ALL | OK |
| GET list / GET one `/v1/time/punch-location-groups` | `require(ATTENDANCE_READ)` = company-wide | OK |
| POST / PUT / DELETE groups | `require(SHIFT_MANAGE)`; delete under `lock_kind` (no policy can start naming it) | OK |
| PUT / DELETE `/v1/time/employees/{id}/punch-policy` | `require(SHIFT_MANAGE)` before the employee lookup | OK |
| GET `…/punch-policy/effective` | `grants(ATTENDANCE_READ)` (403 only when held nowhere), out of reach = 404 like unknown | OK |
| POST / PUT / DELETE `/v1/time/policies` (kind PUNCH_LOCATION) | existing `require(SHIFT_MANAGE)` | OK |

Permission matrix covers the new routes; the DB test proves a manager gets 403 on set and 404 on someone out of reach.

### IDOR through ids in bodies
- `location_ids` / `check_in_location_ids` / `check_out_location_ids` → `known_locations` binds the tx tenant → 400
  UNKNOWN_ID, same answer for another tenant's id and a random one (no existence oracle).
- `policy_id` (override) → must be in `load_kind(PUNCH_LOCATION)` of this tenant → 400 UNKNOWN_ID (also refuses a
  policy of another kind — tested).
- `punch_location.location_group_id` → `groups::exists` tenant-bound → UNKNOWN_ID.
- `employee_id` path → `employee_facts` tenant-bound → 404. Backed by RLS + composite FKs in any case.

### Fail-closed defaults
- No PUNCH_LOCATION row → `PunchLocationRules::builtin()` = BLOCKED, channels `[MOBILE]` (web off, O2).
- Seeded default (`ensure_default`) uses the same built-in rules, `is_default = true`; unmark / delete of the default
  refused (DEFAULT_REQUIRED / IS_DEFAULT); one default per tenant by a partial unique index.
- `decide()`: BLOCKED first, then channel, then position required. Archived or unfenced locations never match.
  A group whose locations lost their fences gives no allowed place (refusal, not acceptance).

### No coordinates in audit or logs
- Fence audit = `fence_set`, `radius_m`, `version`; location `snapshot` / `head_snapshot` have no fence; DB test
  greps `audit_events` for `latitude|longitude|24.71|46.67` = 0. Override audit = `policy_id`, `version`; group audit
  = ids and names. No `tracing` call carries a coordinate (grep of the head).

### PDPL
- S1 writes no position (table only). Purpose / basis / retention / notice are specified in the card §4 (legitimate
  interest for outside-fence positions, notice acknowledgement not consent, 30–180 days, legal hold).
- Minimisation in the schema: 4 decimals (~11 m), only for punches not inside a fence, `purge_after NOT NULL`,
  indexed for the purge job, ON DELETE CASCADE with the punch.
- Fence centres are company data. Restore-drill seed uses synthetic coordinates (central Riyadh) only.
- New crates (`geo` 0.34 + 14 transitive) all from crates.io; no default features.

## Backlog (T-0116, non-blocking)
- **s607-1 (S2 gate)** — No S2 code may INSERT into `time_punch_positions` unless the S4 purge job and the notice
  acknowledgement (`privacy_notice_acks`) ship in the same release; otherwise positions outlive their stated retention.
- **s607-2 (S2, DB)** — Cap retention in the DB, not only in the api: e.g.
  `CHECK (purge_after <= (created_at AT TIME ZONE 'Asia/Riyadh')::date + 180)` on `time_punch_positions`
  (claude-db to word it as expand-safe).
- **s607-3 (S4)** — `app_user` holds DELETE on `time_punch_positions`: any request path could remove a position under
  legal hold. When the S4 job lands (runs as `app_worker`), revoke DELETE from `app_user`, or make every delete pass
  the hold check.
- **s607-4 (S2)** — `time.punch.position.read` + data scope + audited read must exist before any read path of positions
  (card §4); `app_user` already has SELECT, so the guard is only in code — add a permission-matrix row for it.
- **s607-5 (low, PDPL)** — The effective policy sends every fence centre to the employee (ANYWHERE /
  ANY_COMPANY_LOCATION) and the work-location list now carries coordinates to anyone with `people.employee.read`. If a
  company fences a remote worker's home, that centre becomes personal data shown company-wide. Suggest: in ANYWHERE
  return no centres (the server flags), and a hint on the fence screen ("do not fence a private home").
- **s607-6 (tests)** — Add API-level cross-tenant probes with real ids of tenant B (B's work location in
  `location_ids`, B's PUNCH_LOCATION policy as `policy_id`, B's group as `location_group_id`, B's employee in the
  path), asserting the same answer as a random id. Code is safe today; tests use random ids only.
- **s607-7 (low)** — `GeoPoint::parse` accepts up to 15 decimals and rounds to 6; fine, but S2's position input should
  round to 4 decimals before insert as stated (keep the rounding server-side, never trust the client).

## Not run
No build or test run (Rust slot taken, as instructed). Verdict rests on reading the head diff.
