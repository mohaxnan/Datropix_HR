# Daily report — claude-backend — 2026-12-26 — T-0264 S1 (server)

## Goal
HR sends a draft's new hire an invitation. He signs in to his own pre-hire space only, accepts the privacy notice, fills
the fields the company chose, uploads its papers (files content/scan check) and sends his file. Nothing else of the
company is reachable for him; when HR finishes the draft the space becomes the employee's.

## Done
- PR #720 on branch `task/T-0264-s1` (from main 33b2c55f; origin/main merged after #713). Migration **0090**
  `0090_prehire_space.sql`, stripped sha256 (`sed 's/--.*$//' | grep -v '^\s*$' | sha256sum`):
  `444b307f5707d794c09592fe3ba06365bf3d4f1b730c9aece4c88b3c03a60dd2`.
- **Migration**:
  - `user_memberships.kind` (member / prehire). The kind changes once, prehire -> member. A pre-hire membership never holds a role (trigger, 42501).
  - Four tenant tables, with RLS FORCE and column grants: `prehire_form_fields`, `prehire_paper_types`, `prehire_spaces` (sealed submission, notice version + time), `prehire_space_papers`.
  - `user_invites`: kind 'prehire' + `prehire_space_id`; role codes are required for a member invite and empty for a pre-hire one.
  - `auth_invite_accept` replaced in place (d707-2).
  - s707-1: triggers on `user_memberships` (active -> not active) and `membership_roles` (delete, or a role/scope change) revoke the inviter's open invitations.
- **people::prehire**:
  - the company form (22 catalogue codes in 7 sections, built-in default, up to 30 papers);
  - invite / resend / cancel return the open tx, so the api adds the identity invite and commits once;
  - `hire_in` runs on draft finish: membership -> member (no role), `employees.membership_id` linked;
  - `discard_in` runs on draft discard;
  - the person's own get / privacy / save / submit (required fields, required papers with a CLEAN file);
  - `PrehirePapers` files owner: the person may add or remove while OPEN and after the notice; HR may only open or check again; anyone else gets 404;
  - drafts do not expire while a space is live.
- **identity**:
  - `InviteKind::Prehire` (the company invite routes refuse it with PREHIRE_INVITE);
  - `MembershipKind` on CurrentSession / SessionView;
  - `prehire_invite_in` / `prehire_resend_in` / `prehire_revoke_in` / `prehire_invite_of`.
- **Coordinator add-on**: `send_actions_email` sends `client_id` = `IdentityConfig.invite_client_id` (default `datropix-invite`, env `KEYCLOAK_INVITE_CLIENT_ID`, optional). The fake Keycloak answers 400 for any other client. Issue `2026-12-26_T-0093-invite-client-id-backend.md` is RESOLVED. The add/add conflict with #713 was resolved by keeping our RESOLVED copy.
- **api**:
  - 10 routes (`/v1/people/prehire-form`, `/v1/people/employee-drafts/{draft_id}/prehire[/invite|/resend|/cancel]`, `/v1/prehire/me[/privacy|/submission|/submit]`);
  - session layer: a pre-hire session outside `PREHIRE_ALLOWED` (18 entries) gets 403 `session` PREHIRE_ONLY;
  - `PrehirePapers` registered in `file_owners`; permission matrix exclusions.
- **Tests**:
  - `people/tests/prehire_db.rs` (5);
  - `api/tests/prehire_api.rs` (3, incl. the router walk);
  - `files_api` owner list;
  - registries: db TENANT_TABLES 133 + seeds, isolation 4 rows + 5 FK probes + 2 FkTargets + fixture draft/space, `identity_schema` user_invites columns, restore-drill seed (claude-devops path, the T-0249 precedent).
- **Contract**: hand-written YAML for 19 schemas and 10 operations, plus SessionView.membership_kind and InviteKind PREHIRE. Client regenerated with node (generate only). 8 web/e2e session mocks got `membership_kind: 'MEMBER'` (new required field).

## Decisions
- No new permission: HR uses `people.employee.write` (the right that owns drafts).
- `prehire_spaces.membership_id` has no FK. Only the accept door (app_definer) writes it, and I-SQL-7 needs a runtime-write probe for every tenant FK.
- d707-4 (role scope on the invite) left out: a pre-hire invite hands out no role.
- A pre-hire invite revokes only the open invites of its own space. Another open invite to the same address is refused (409 INVITE_OPEN).
- Cancel keeps the submission and ends access (membership suspended, sessions revoked).

## HANDOFF
- State: PR #720 open, CI green on run 51905486524 (head 9cf1733f). Earlier runs found: three non-literal query texts
  (static scan), an expired-invite test that edited an invite row, owner-pool reads under FORCE RLS, an open tx at
  drop, and a real bug (finish / discard of a draft past 30 days left the draft) — all fixed. Not merged (never by the author).
- Next: claude-security (the invite link, what a not-yet-employee can reach, PDPL notice) and claude-db (0090 sign-off) review. Then the S1 screen (claude-web), which needs:
  - draft page: "send to the new hire" dialog (e-mail + sections), status / resend / cancel from `getPrehireStatus`;
  - company form page (`getPrehireForm` / `updatePrehireForm`);
  - the new hire's space: notice (text + `privacy_notice_version`), the asked sections from `space.fields`, paper upload via `/v1/files` (`owner_type` `prehire_paper`), save (`version`) and send; a session with `membership_kind` PREHIRE must route only there.
- Open: retention of closed / unhired submissions; privacy notice texts (ux); users list shows pre-hire memberships
  without a kind; open invites after hire are not revoked (the door refuses them anyway); S2 (HR review / publish) not
  started.
