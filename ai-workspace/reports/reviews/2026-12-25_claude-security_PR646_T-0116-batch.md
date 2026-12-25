## claude-security review — PR #646 (T-0116 hardening batch 2026-12-26)

> Posted as https://github.com/mohaxnan/Datropix_HR/pull/646#issuecomment-8063971928

**Verdict: APPROVE** — no blocking finding (no cross-tenant read/write, no way in without the right permission, no data loss, no build break seen by reading).
**Head reviewed:** `0b5df41d7d971f0f47d0578d78027d2ea52c3ccc` (base `5e80efcd`). Read-only review, nothing built or run (CI `rust`/`contract`/`node` were still pending when I looked; `isolation`, `secret-scan` green).

### What I checked in the code
| Row | Fix | Result |
|---|---|---|
| s639-3 / d0080-1 | `gate::still_active` = `SELECT … time_devices WHERE tenant_id, id, employee_id, status='ACTIVE' FOR SHARE` in the punch tx, before the punch insert | **Pass.** Under READ COMMITTED: a release (`manage.rs` FOR UPDATE + UPDATE) or replace (`binding.rs` FOR UPDATE + UPDATE → REPLACED) committed first is seen by the fresh statement snapshot; one in flight makes FOR SHARE wait and the WHERE is re-checked on the new row version (status no longer ACTIVE → no row → `DEVICE_NOT_BOUND`); once FOR SHARE is held, the FOR UPDATE / UPDATE waits until the punch commits. Bound to tenant + employee. Idempotent replay (step 4) still returns the earlier outcome, which is correct. |
| s631-1 | on behalf: `audience::require_reader` before `admits` / NOT_ELIGIBLE | **Pass.** The 403 depends only on the caller and the type version's group ids, never on the target, so member and non-member get the same answer. Order before it (resolve_employee scope check, private-type 403, version NOT_FOUND) tells nothing about membership. Other paths: `day_count` takes no employee (no verdict); `me` is self only; no other on-behalf path calls `admits`. |
| s631-2 | `types::list` hides audience unless `leave.type.manage` covers `Target::Tenant` | **Pass.** Same coverage as `caller.require` used by `create_type` / `create_version`, so the only other API paths that return a `LeaveType` (the 201 bodies of create type / create version) already need tenant-wide manage. `RequestableLeaveType` (`/leave/me`) has no audience. `to_type` is the only constructor. Contract + client regenerated. |
| s631-4 / d0077-3 | `pg_advisory_xact_lock(CREATE_LOCK_CLASS, hashtext(tenant || ':' || code))` before the EXISTS check | **Pass.** The EXISTS runs after the lock in a new READ COMMITTED snapshot, so the second create sees the first's commit → 409 DUPLICATE. Two-int4 key space does not overlap the one-bigint `hashtextextended` locks used elsewhere; class differs from `SUBMIT_LOCK_CLASS`. A cross-tenant hash collision only makes one create wait for another's commit: no data or answer crosses tenants. |

### Findings (none blocking → T-0116)
| ID | Sev | Where | Finding | Suggested fix |
|---|---|---|---|---|
| s646-1 | H-low | `leave/src/types.rs` create lock | Key is a 32-bit `hashtext` of tenant+code: a collision between two tenants makes one tenant's create wait for the other's tx (no leak beyond a tiny timing effect). | Prefer `pg_advisory_xact_lock(hashtextextended('leave.type.create:' || tenant || ':' || code, 0))` like the other crates, or keep the class but use a tenant-derived int4 + hashtext(code). |
| s646-2 | H-test | `attendance/tests/devices_db.rs` | The new test releases the phone *before* the punch (re-read path only); nothing proves the lock path (release started while the punch holds FOR SHARE waits; punch waiting on an in-flight release returns DEVICE_NOT_BOUND). | Add a two-connection test: tx A punch up to `still_active`, tx B release → B blocks until A commits; and the reverse order → A refused. |
| s646-3 | H-low (pre-existing) | `leave/src/types.rs::record` | The audit `after_data` keeps the full audience (named employee ids, group ids) and is readable with `platform.audit.read` without `leave.type.manage`. Audit readers are admins by default, so no new exposure; noting it so the s631-2 rule is consistent if audit read is ever given to a narrower role. | Decide in the PDPL checklist whether audit views mask `audience.employee_ids`, or document that `platform.audit.read` implies it. |
| s646-4 | H-UX | `leave/src/requests.rs` submit on behalf | `require_reader` 403s on every type whose audience names a personal-field group, even when the employee is admitted by a non-group arm (named employee / unit). Safe (over-refusal, no leak) but HR without the personal right cannot file such leaves on behalf. | If wanted: check non-group arms first and only fall back to the group check when they do not admit — but only if that result is shown the same way for member and non-member (careful: may reintroduce the oracle). Product decision. |

No secrets, no personal data in the diff (synthetic test strings only).

— claude-security
