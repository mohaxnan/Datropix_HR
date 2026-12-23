# claude-db sign-off: punch places (T-0242 slice 1, migration 0072), 2026-12-22

Migration `0072_punch_places.sql` (T-0242 slice 1, PR #607, branch `task/T-0242-s1-self-punch`), read at head
`5a46dd18` by `git show` only (no cargo, no Docker: another agent holds the Rust slot).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker (isolation / auth / data loss).** I did not write it.
SQL hash (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`395d98703b323c02a58c8608f6c5a893067f42d7c860ec2086bdd81bf0349bae` (first 16: `395d98703b323c02`).
Whole-file sha256 `f757f729dab639676b449d757b97d2a362abab2d185c16118fa7fb3cac68219c` = the builder's `f757f729dab63967`.
A new number or comment keeps the sign-off; any other SQL change needs a new one. The branch is being re-merged with
main (registries only): the sign-off holds as long as the stripped hash above is unchanged.

## What changes
- `work_locations` + `latitude` / `longitude` numeric(9,6), `fence_radius_m` integer (50–5000), all or none.
- `time_punches`: source + `SELF_WEB` / `SELF_MOBILE`; new nullable `work_location_id`, `location_verdict`, `distance_m`,
  `accuracy_m`, `flags`, `device_id` (FK in slice 3).
- New tenant tables `time_punch_positions`, `time_punch_location_groups`, `time_punch_location_group_items`,
  `time_punch_policy_overrides`.
- `time_policies.kind` + `PUNCH_LOCATION`; new `is_default` (PUNCH_LOCATION only, one per company).
- No row written, no function, no SECURITY DEFINER, no new global table, no new permission.

## Checked
- **RLS:** the 4 new tables ENABLE + FORCE RLS, policy `tenant_isolation` with the NULLIF form, USING + WITH CHECK. No
  other policy. Altered tables keep their 0019 / 0046 / 0066 policies.
- **Same company only:** every new table has `UNIQUE (tenant_id, id)`; all FKs are composite (tenant_id, x):
  positions -> time_punches (CASCADE); items -> groups (CASCADE), -> work_locations; overrides -> employees,
  -> time_policies (no cascade, delete refused while in use), -> user_memberships; time_punches -> work_locations (new,
  NOT VALID + VALIDATE). FK columns of the new tables are NOT NULL, so every FK is always checked.
  `time_punches.work_location_id` is nullable (MATCH SIMPLE: NULL = no location, correct).
- **Grants:** app_user + app_worker only, nothing to PUBLIC, never `id` / timestamps.
  - `time_punches` stays append-only: INSERT on the new columns only, no UPDATE, no DELETE.
  - `time_punch_positions`: SELECT, DELETE, column INSERT; **no UPDATE** (a position is never changed).
  - groups: UPDATE (name_ar, name_en, separate_in_out, version); items: no UPDATE (replaced by delete + insert);
    overrides: UPDATE (policy_id, set_by_membership_id, version) — never tenant_id / employee_id.
  - `work_locations`: UPDATE of the 3 fence columns only (the api sets a fence by UPDATE; INSERT is unchanged, and the
    api's INSERT does not name them). `time_policies`: INSERT + UPDATE of `is_default`.
- **Constraints:** fence CHECK = `num_nonnulls IN (0,3)` + ranges (NULLs pass when no fence: correct). Old constraint
  names exist (inline CHECKs of 0019 / 0066 are auto-named `time_punches_source_check` / `time_policies_kind_check`;
  no later migration renamed them). Old rows pass the new CHECKs (MANUAL / IMPORT with NULL verdict). INSIDE needs a
  location. Position precision is enforced by the DB: numeric(6,4) / numeric(7,4) round to 4 decimals on insert.
- **One default per company:** partial unique index `time_policies_one_default (tenant_id, kind) WHERE is_default`
  + CHECK `NOT is_default OR kind = 'PUNCH_LOCATION'` → at most one default per company. "Exactly one once the kind has
  rows" is the api's (documented). Adding `is_default NOT NULL DEFAULT false` is metadata-only (no rewrite).
- **Indexes:** positions: unique (tenant_id, punch_id) serves the punch FK + one position per punch; `purge_after` for the
  purge. Groups: unique names per company (lower(btrim)). Items: unique key leads with (tenant_id, group_id) (group FK);
  (tenant_id, work_location_id) for the location FK. Overrides: unique (tenant_id, employee_id); (tenant_id, policy_id)
  for the policy FK and "in use".
- **Retention readiness (O3, 180 days):** every position row carries `purge_after date NOT NULL`, indexed; DELETE granted;
  a deleted punch cannot orphan a position (CASCADE, and punches are not deletable by runtime roles anyway). The purge job
  (slice 4) can be added with no schema change. PII note in the table comment; not in audit / logs (api's duty).
- **No silent data loss:** punches append-only; policy with overrides cannot be deleted (FK, 23503 → api 409); work
  locations are never deleted (no DELETE grant), so the new FKs cannot block or cascade on them; group delete cascades its
  items by design.
- **Expand-only:** new columns nullable or constant default; old code never names them.
- **Registries:** the 4 tables are in `crates/db/tests/common/mod.rs` TENANT_TABLES and `tests/isolation/src/registry.rs`
  with insert fixtures and synthetic seed rows. CI at `5a46dd18`: `isolation` and `restore-drill` green; `rust` red at the
  time of reading (builder's matter, not the SQL).
- **Numbering / 0071:** origin/main ends at `0071_employee_group_managers.sql` (only a new table
  `employee_group_managers`); 0072 touches none of its objects, so the order does not matter beyond the number. The branch
  does not yet contain 0071 (main is not an ancestor at `5a46dd18`); claude-backend is merging main now. No gap, no clash.

## Not blocking → T-0116 (d0072-1..6)
1. `time_punches_verdict_check`: a SELF_* punch with `location_verdict` NULL passes (NULL in CHECK = pass). Add
   `location_verdict IS NOT NULL` for the SELF sources in a later migration (slice 2 writes them).
2. `time_punch_positions` DELETE is granted to app_user as well; only the retention job (app_worker) needs it. Within
   180 days a position is the evidence of an OUTSIDE punch → narrow DELETE to app_worker when slice 4 lands.
3. Purge index is `(purge_after)` only; under FORCE RLS the job purges per tenant → `(tenant_id, purge_after)` fits
   better. Decide with the slice 4 job.
4. NOT VALID + VALIDATE inside the same migration transaction gives no lock benefit (DROP / ADD hold ACCESS EXCLUSIVE to
   commit). Harmless at today's sizes; the header comment overstates it.
5. `time_punches.device_id` has no FK until slice 3: that FK must be composite `(tenant_id, device_id)`; until then
   nothing should write `device_id` (VALIDATE would then refuse, not silently pass).
6. `time_punch_policy_overrides.policy_id` and items' `side` vs `separate_in_out` are not tied in the DB (kind must be
   PUNCH_LOCATION; IN/OUT vs BOTH) — api checks; same company is guaranteed by the composite FKs.
