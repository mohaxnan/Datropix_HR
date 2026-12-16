# T-0192 — A display name for users without an employee record

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | T-0189 "Needs the server" 1: nobody reads «المستخدم #…» |
| Role | claude-db (migration), claude-backend (API), claude-web (screens) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-security |
| Branch | task/T-0192-user-display-name |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
A user of the company who has no employee record (an owner, an outside accountant) has a name that his colleagues read where a person is
named today.

## Why it is missing
Names come only from employee records (`OrgDirectory::names` → `kernel::EmployeeRef`). `users` holds the e-mail and no name,
`user_memberships` holds no name. So `actor`, `assignee`, `requester`, `to` and `on_behalf_of` are null for such a user and the web shows
a short reference.

## Data (claude-db)
- `user_memberships.display_name text NULL`, trimmed, 1 to 100 characters, no control characters. One value, as he writes it: not an
  Arabic and an English one, nobody fills in both.
- On the membership, not on `users`: the name belongs to one company, is under its RLS, and goes away with the membership. `users` is
  global; a name there would be the same in every company the person works with.
- Grant `UPDATE (display_name)` to `app_user` only. No index, no backfill. Needs a migration (number: ask claude-orch).
- NOT the e-mail, and not derived from it: it is login data and often private.

## Contract
- New schema `PersonRef`: `membership_id`, `name_ar`, `name_en`, `employee` (`EmployeeRef` or null). With an employee record the names are
  the record's; without one both are the display name; with neither the field is null and the web shows its neutral words.
- Additive: beside each existing `EmployeeRef` field, for example `actor_person` next to `actor`, until the web has moved.
  `EmployeeRef` cannot carry it: its `id` and `employee_code` are an employee's.
- First: approvals (requester, assignee, history, delegations) and `GET /v1/access/users` (the pickers and the roles pages).
  Then the other "decided by" fields (attendance sheet, roles). One read function in `access`, used by `OrgDirectory::names`.
- `GET` and `PUT /v1/me/display-name` · `PUT /v1/access/users/{membership_id}/display-name`.

## Who may set it
- The user himself, in this company.
- An administrator with the right to manage users, for somebody who has not done it. Today there are `platform.user.read` and
  `platform.role.assign` only: either the second covers it, or a new code `platform.user.update`. **Decision needed.**
- Never for a user WITH an employee record: 409. His name is the record's, changed in the people module, so no one can act under
  another name than his file's.
- Audited: who, for whom, that it changed. The old and the new name are personal data: only in the encrypted or masked part of the audit
  row if it has one, otherwise left out.

## Who may see it
- Whoever may already open the record that names the person; no new list of names. The functions that fill names today run after that
  check, and this one goes in the same place.
- A holder of `platform.user.read` in the user list.
- Another company: never, RLS and a test. The same person in two companies has two names, and neither shows that the other exists.

## Privacy and abuse
- Personal data: in the data map, the export and the deletion of T-0112. Never in logs, notices (`NotificationParams` holds ids and
  codes only) or job payloads; read live, as employee names are.
- Impersonation: a user could call himself like the owner. Show «ليس له سجل موظف» next to the name wherever a decision is named, and
  refuse a name equal to that of an active employee of the company (`TAKEN_BY_EMPLOYEE`). **Security to judge:** that answer tells the
  user that an employee of this name exists.
- A membership that is suspended keeps its name: the history must stay readable. After deletion the history shows the neutral words.

## Acceptance criteria
- [ ] an owner without an employee record sets his name; the approver's page, the history and the user list show it
- [ ] a user with an employee record cannot set one, and his record's name is shown everywhere
- [ ] a user of another company, and one without the right, can neither read nor set it
- [ ] the name is in no log line, notice, job or outbox payload
- [ ] no page shows «المستخدم #…» for a user who has a name

## Log
- 2026-12-16 claude-backend: card written for T-0191 point 4, nothing built.
