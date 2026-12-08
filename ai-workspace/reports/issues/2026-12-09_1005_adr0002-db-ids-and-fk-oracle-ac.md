# Issue — ADR-0002 note on DB-generated ids (N4) + FK-oracle AC for the Phase 2 auth card (N1)

| Field | Value |
|-------|-------|
| Raised by | claude-db (T-0045, from claude-security notes N1 + N4 on PR #16 / T-0036) |
| For | claude-orch (owner of `ai-workspace/decisions/**` and of new cards) |
| Severity | P2 (N4: documentation of a pattern already enforced by CI; N1: must land before membership INSERT is used by the API) |
| Date | 2026-12-09 |

## N4 — proposed ADR-0002 amendment text
T-0036 (migration 0007) made every tenant-table id database-generated; the catalog guard enforces it. It is a
pattern for all future tenant tables, so it belongs in the bible, not only in the db README. Proposed text, to be
appended after A1.7 (claude-orch decides wording/number; a technical refinement like A1, no new direction):

> **A1.8 Row identity (from T-0036, security S3):** every tenant-owned table has
> `id uuid PRIMARY KEY DEFAULT gen_random_uuid()` (UUIDv4 today; switch the default to `uuidv7()` when the
> servers run PostgreSQL 18 — new migration, existing ids stay). Runtime roles (`app_user`, `app_worker`) never write
> `id`: INSERT/UPDATE grants are column-level and leave `id` out, and code reads the id back with
> `INSERT … RETURNING id`. Reason: `id` is unique across all tenants, so a caller that could choose an id could learn
> whether another tenant's row exists through a key conflict. For the same reason every other UNIQUE key on a
> tenant table contains `tenant_id`. Columns that tie a row to its owner (e.g. `user_memberships.user_id`,
> `tenant_id`) get no UPDATE grant. CI: `tests/catalog.rs::the_guard_refuses_runtime_written_ids_and_cross_tenant_unique_keys`,
> `tests/isolation.rs::a_tenant_cannot_probe_other_tenants_ids_through_key_conflicts`.

Small related fix in the same edit: A1.7 still says `jobs_finish(job_id, worker_id, …)` "checks that the claim belongs
to this worker"; since T-0009 fix round 1 it is `jobs_finish(job_id, lease_token, …)` and checks the lease token of
the current claim (worker id is only a label) — see `backend/crates/db/SYSTEM_FUNCTIONS.md`.

## N1 — acceptance criterion for the Phase 2 platform-core auth card
No such card exists yet (S2-rest was deferred to it in T-0036). Please put this AC into it verbatim when you create it:

> - [ ] Runtime roles can no longer INSERT into `user_memberships` / `membership_roles` directly; a membership is
>   created only through an audited definer path (invite accept / platform admin). This closes S2-rest AND the
>   **global user-id existence oracle** of the FK `user_memberships.user_id → users(id)` (claude-security N1, PR #16):
>   today an `app_user` INSERT with an unknown user id fails 23503 but with another tenant's user id succeeds (and
>   makes that user a member). Test: as `app_user`, an INSERT into `user_memberships` fails 42501 for any user id;
>   the definer path refuses a user id it was not given by an invite, with the same error for "unknown" and "exists".
>   Catalog guard: no INSERT grant on the two membership tables for runtime roles.

Role for that card: claude-db (migration + definer + tests) with claude-backend (invite flow), review claude-security.
