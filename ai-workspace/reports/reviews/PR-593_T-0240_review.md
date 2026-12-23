# Review — PR #593 (T-0240 groups parity slice 2) — claude-qa

| Field | Value |
|-------|-------|
| PR | #593, reviewed head `7bf7f595`; main merged locally → `0a316f03` (noreply identity), CI re-run |
| Card | `ai-workspace/tasks/active/T-0240_groups-parity-slice-2.md` |
| Migration | 0071 SQL hash (comments stripped) `cfa9e6d3336eb749…` = claude-db sign-off: unchanged |
| Verdict | **CHANGES REQUESTED** (2 blocking findings, both personal-data leaks; one round) |

## Blocking findings
1. **Employee list `group_id` filter bypasses the personal-field right.** `people::employees::binds`
   (`backend/crates/people/src/employees.rs` ~L1003) resolves the group with `groups::resolve::resolve` and no
   `may_use_fields` check. A caller with `people.employee.read` but without `people.personal.read` filters the
   list by a group whose rule reads a PERSONAL choice field and gets exactly the people holding those choices
   (names, codes, total count). The same list's direct custom-field filter returns 403 for a PERSONAL field
   (`custom_fields.rs` ~L1527), so this is a bypass of that rule and of the card AC "without
   `people.personal.read` → 403 on … members". Fix: in `binds`, when `filter.group_id` is set, refuse 403
   (same message as `may_use_fields`) if the group's rules read a PERSONAL field and `reader.rights` cannot
   read PERSONAL; DB/API test for it.
2. **Approvals audience preview leaks members of such a group.** `approvals::designer::preview_audience`
   (needs only `approvals.type.manage`) returns `count` + up to 20 employee ids through
   `OrgDirectory::group_members` → `groups::resolve::resolve` (`people/src/directory.rs` ~L599), with no
   personal-right check. Fix (one of): `group_members` port takes the caller's personal right and refuses 403
   for a group reading a PERSONAL field; or `set_audience`/`preview_audience` refuse such a group for a
   caller without `people.personal.read`. Evaluating `admits` for a request's own subject (his own data) and
   approver routing may stay unchecked. Test for the preview.

## Checked and fine
- Isolation: `employee_group_managers` ENABLE+FORCE RLS, tenant policy, composite FKs; all reads/writes bind
  `tenant_id`; UNDER_EMPLOYEE ids validated inside the tenant (`EXISTING_IDS`), reporting line read with
  `tenant_id = $1` in the tenant tx → no cross-tenant walk. Isolation suite row + 2 FK probes; CI isolation green.
- Groups endpoints: `may_use_fields` on create, update, preview, members; `hidden_counts` nulls the count in
  list and detail. Extra-manager validation (NOT_FOUND / INACTIVE / DUPLICATE / REQUIRED / TOO_MANY), audit
  snapshot ids only. Guard FIELD_USED_BY_GROUP on delete/archive and on removed choices; category is locked
  (a field cannot turn PERSONAL after a group uses it). Cycle-safe walk with unit test. CI at `7bf7f595`
  fully green (rust, isolation, node, contract, e2e, ci-gate).

## Not blocking → T-0116
- t0240-1 `publish_check` AUDIENCE_EMPTY tells a type manager whether a personal-field group is empty (1-bit oracle).
- t0240-2 guard vs concurrent group save not serialized (card known limit).
- t0240-3 membership read of a PERSONAL field writes no `people.personal.view` audit (card known limit).
- t0240-4 guard scans `strpos(rules::text, field_id)` over all groups: fine now; index/JSON path if groups grow.
- claude-db d0071-3/4/5 (main-manager exclusion api-only; departed extra manager stays stored; O(people × depth) walk).

## Re-check (items 1–2 only) — head `1f23ac51` → **APPROVE**
1. Fixed: `employees.rs::binds` calls `groups::require_personal_right(tx, reader.rights, &[group])` before
   resolving → 403 like the direct custom-field filter. DB test in `groups_db.rs` (personal group refused, JOB group lists 3).
2. Fixed: `OrgDirectory::require_group_reader` (default no-op; people impl = `Rights::of` + `require_personal_right`)
   called in `preview_audience` and `set_audience`; subject check and routing untouched. DB test: a manager without
   the personal right gets 403 on preview and save; HR previews count 1.
- 0071 hash still `cfa9e6d3336eb749`. Main (#595) merged locally with noreply → `41677147`, ci-gate green after one re-run of an unrelated flaky web test (custodySteps.test.tsx), merged as `eb916654`.
