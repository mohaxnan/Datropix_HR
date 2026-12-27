# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  01:06
Phase:       Phase 4 — Core HR features
Tasks:       T-0264 (ACTIVE; S4 server in review, S4 web and S5 open)
Short Title: T-0264 S4 server — invitation tracker (list, counters, bulk send / re-send / cancel), no migration

## What Was Done
Goal in one line: one list of the company's people by where their invitation to sign in stands, a counter per state
that equals its filtered list, and bulk send / re-send / cancel that reuse the existing invitation functions.

- Routes: `GET /v1/people/invitations`, `GET /v1/people/invitations/counts`,
  `POST /v1/people/invitations/send`, `/resend`, `/cancel`.
- `people::invitations` (new): rows = ACTIVE employees in the reader's reach + live drafts (for a reader with
  `people.employee.write` company-wide); state per row; pure rule `step_of` per bulk action with a skip code per row.
- `identity::invite_standings_in` (new, read only): newest invitation per address (MEMBER) and per pre-hire space
  (PREHIRE), state read against the database clock.
- api `routes/invitations.rs` composes both (people never reads `user_invites`): one read transaction, then one
  transaction per row through `create_invite` / `resend_invite` / `revoke_invite` and
  `prehire::resend|cancel` + `prehire_resend_in|prehire_revoke_in`.
- Contract first in `contracts/openapi.yaml`, client regenerated with `npm --prefix contracts/tools run generate`.

How each state is derived:
- ACCEPTED: `employees.membership_id` set, or the newest company invitation to the work e-mail is accepted (`linked`
  tells which); draft: its live space has a membership.
- WAITING: newest invitation open and not past `expires_at`.
- EXPIRED: newest invitation unused and `expires_at <= clock_timestamp()` at read time (no job).
- NEVER_INVITED: none, or the newest one revoked (the row still carries it, standing REVOKED).
- NOT_DELIVERED: not live. Invitation e-mails are ordered from Keycloak; its delivery result is not read by us
  (T-0173's failing notice covers `email_outbox` only).

Tests run locally (own target, debug=0, Postgres on 127.0.0.1:5432):
- `cargo fmt --all --check`: clean.
- `cargo clippy -p people -p identity --all-targets --all-features --locked -- -D warnings`: clean;
  `cargo clippy -p api --lib --test invitations_api --test permission_matrix --all-features --locked -- -D warnings`: clean.
- `cargo test -p people --lib invitations`: 6 passed. `cargo test -p people --test invitations_db`: 7 passed.
- `cargo test -p api --test invitations_api`: 3 passed, 1 failed with a 500 on the existing pre-hire invite route while the
  machine load was ~175; the same test alone right after: passed (20 s). Read as load, to be confirmed by CI.
- Contract: `dump-openapi` + `npm --prefix contracts/tools run check -- --server-json …`: "Contract check OK"; tools tests 21 passed.
- NOT run locally: `permission_matrix` (free disk fell to 13 GB; CI runs it), the full workspace.

## Files Changed
- `backend/crates/people/src/invitations.rs` (new), `src/lib.rs` (+1 line), `src/drafts.rs` (`live_people`, two helpers `pub(crate)`),
  `tests/invitations_db.rs` (new)
- `backend/crates/identity/src/service/invites.rs` (`InviteStanding`, `invite_standings_in`), `service.rs`, `lib.rs` (exports), `README.md`
- `backend/bins/api/src/routes/invitations.rs` (new), `src/routes.rs`, `tests/invitations_api.rs` (new), `tests/permission_matrix.rs` (5 rows)
- `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts` (generated)
- card T-0264 (status, S4 server notes, S5, evidence, log), this report, my notebook

## Decisions Made
- claude-orch, 2026-12-28: S4 sends to the work e-mail only (`NO_WORK_EMAIL` skip), `linked` flag, no migration; the
  invitation tied to the employee + link on accept + personal e-mail = S5 with migration 0121 (claude-db review).
- Mine, for review: a cancelled invitation reads NEVER_INVITED; without `state` the list leaves out ACCEPTED; bulk cancel
  never cuts off a person who joined (ALREADY_ACCEPTED); the first invitation of a draft is not sent from the tracker
  (it needs the address and the sections); reading invitation states needs only `people.employee.read`.

## Issues Encountered
- None filed. Free disk fell under 15 GB twice during the session (other worktrees' target dirs); told claude-orch.

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: S4 server complete on `task/T-0264-s4-server`, PR open; nothing half-done.
- Next concrete step: read the PR's ci-gate; then S4 web (claude-web) and S5 (migration 0121 by claude-db first).
- Run / open first: `backend/crates/people/src/invitations.rs` (module doc), `backend/bins/api/src/routes/invitations.rs`.
- Traps / gotchas found: `user_invites` rows are close-only (no UPDATE of `expires_at`): an expired fixture is INSERTed
  by the owner with `created_at` in the past. `invite_standings_in` scans the company's invitations (DISTINCT ON); an
  index `(tenant_id, email, created_at DESC)` can go into 0121 if it shows in timings. A member invitation accepted is
  NOT linked to the employee until S5: HR links by hand (`PUT …/user`), the row shows ACCEPTED with `linked: false`.
