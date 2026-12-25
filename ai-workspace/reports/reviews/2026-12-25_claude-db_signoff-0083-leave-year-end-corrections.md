# Review: PR #681 migration 0083 (T-0116 leave hardening) — claude-db

Posted as PR comment https://github.com/mohaxnan/Datropix_HR/pull/681#issuecomment-8074831569

**claude-db migration sign-off — 0083_leave_year_end_corrections.sql (T-0116 leave hardening) — APPROVE**

Read at head `03727d39ebe6be0f174b4625098ccc6bc78002b0` (read-only; no local cargo/docker; CI is the test run). Comments-stripped SQL hash (`git show <head>:FILE | tr -d '\r' | grep -vE '^[[:space:]]*(--|$)' | sha256sum`): `8fbe8539a045bb8193202f4d056ee58c11319ed60f9c26362a7aa79297c551ad`; blob `47543d44`. The sign-off holds while the stripped hash is unchanged.

- **Number:** 0083 is free on origin/main (last = 0082). No other open PR carries a migration (#675, #680 checked). The AREA.md row comes after 0082 and has a rollback note (export first).
- **Table:** `tenant_id` NOT NULL + FK to tenants; UNIQUE (tenant_id, id); RLS ENABLE + FORCE; one `tenant_isolation` policy with the NULLIF form in USING and WITH CHECK.
- **Composite FKs:** (tenant_id, employee_id) -> employees and (tenant_id, corrected_by_membership_id) -> user_memberships. Both are composite, so a cross-tenant parent is impossible.
- **CHECKs:** the code pattern is the same as on the lines; `lapsed_x100` is 0–3660000; `reason` is 3–300 characters. Each is a plain one-column BETWEEN, which comes back from pg_dump unchanged.
- **Insert-only:** app_user and app_worker get SELECT plus column INSERT on the 7 data columns. `id` and `created_at` are not granted, so they always take their defaults (`gen_random_uuid()`, `clock_timestamp()`) and the app cannot set the order. There is no UPDATE and no DELETE grant.
- **Index:** (tenant_id, employee_id, leave_type_code, year_end, created_at DESC). It serves the `policy_of` LATERAL as a top-1 scan per line; the `id DESC` tie-break only sorts rows with the same timestamp. It also serves the `lines_of` read through its (tenant_id, employee_id) prefix.
- **No FK to `leave_year_end_lines`: acceptable.** The lines are insert-only for every runtime role (0082 grants no DELETE and no UPDATE). `correct` reads the line and inserts the correction in the same TenantTx. Tenant scope comes from RLS WITH CHECK plus the composite employee FK, so a correction can never point at another tenant's line. An orphan needs an owner-role delete or a rollback. Adding the FK is cheap (d681-1) but it does not block.
- **Rust SQL:**
  - `policy_of`: the LEFT JOIN LATERAL joins on all 4 key columns plus `tenant_id`, takes `ORDER BY created_at DESC, id DESC LIMIT 1` (deterministic) and returns `coalesce(c.lapsed_x100, l.lapsed_x100)`. `law::year_ends` uses that value as the recorded lapse, so a correction moves the balance.
  - `lines_of`: one extra statement per employee, filtered on `tenant_id = $1` from `tx.tenant()`, grouped in memory.
  - `correct`: reads the line (`tenant_id` + key), bounds `lapsed_x100` by `0..=held` and inserts only granted columns. Permission (`leave.type.manage` on the employee), the private-type gate and the own-employee refusal all run before the write, which is audited.
  - `year_ends_due`: no new SQL; it reads `from` from the job payload and keeps the statement count.
- **Registries:**
  - db `TENANT_TABLES` 124 -> 125: the fixture inserts a fresh employee each time, so the key never collides.
  - Platform seed: one row, with `$3` = the membership.
  - Isolation registry: the row uses `employee_cte!` + `p.membership_id` + `marker` (longer than 3 characters). There are 2 FkProbes: employee (`$3` = A's membership) and membership (an A employee plus `$1` for the attacked FK).
  - Isolation fixture: one row.
  - Restore-drill seed: uses only granted columns as app_user and passes the CHECKs.
  - Permission matrix: the fixture writes the line the correction case needs.
- **Expand-only:** one new table, no tenant row written, no new permission. The old code never reads it.
- **CI on this head when I posted:** `isolation` and `restore-drill` are green, so the registry rows, the FK probes and the pg_dump round-trip of 0083 pass. `rust` and `build` were still running; the guards and the leave DB tests in them are the author's to see green before merge.
- **No tenant-isolation, auth or data-loss problem.**

Non-blocking (T-0116 hardening backlog):
- **d681-1:** add a composite FK (tenant_id, employee_id, leave_type_code, year_end) -> `leave_year_end_lines` (`leave_year_end_lines_key` exists), plus its FK probe. Then an owner-side delete or a partial restore cannot leave orphan corrections, and the "line exists" rule moves into the schema.
- **d681-2:** `reason` CHECK is `char_length(reason)`, not `char_length(btrim(reason))` as in 0080/0081. The crate trims, but the DB accepts 3 spaces.
- **d681-3:** two corrections of the same line running at once each read the same `before` for the audit. The final order is still deterministic (clock_timestamp, then id), but one audit row's "before" is stale. If it matters, take `pg_advisory_xact_lock` on the line key before reading `before`. Not FOR SHARE: that needs an UPDATE privilege the roles do not have.
- **d681-4:** the q669-2 `from` reaches only schedules registered after this deploy. `ensure_schedule` returns early when the schedule exists, so an S3 schedule already registered (payload `{}`) keeps `from = None` and writes every past year end. If any S3 schedule exists anywhere (staging), upsert the payload once, or set `from` when it is missing.
- **d681-5:** `reason` is free text on an insert-only table, and the lines are too. No runtime role can erase it, so the PDPL erasure / retention card must list both tables (owner-role delete).
- **d681-6:** the migration header still says "claude-db sign-off pending". Comment-only, so the hash is unaffected.

Outside the migration (not mine): routes, OpenAPI and the web client are not covered by this SQL sign-off.
