# T-0173 — Notifications also arrive by email

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests slice 3 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (texts) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0151 (email field) · Owner answer 5 (which mail server) |
| Reviewer | claude-security |
| Branch | task/T-0173-email-notifications |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
A manager learns by email that something waits for him, opens the link, signs in and decides. The email itself gives nothing private away.

## Scope
In:
- Email for a chosen set: approval waiting, request decided, task due, document about to expire, payslip ready.
- Text holds the kind of notice, a count and a link. No names, amounts, reasons or identity numbers.
- Arabic and English by the person's own language; plain text beside the designed version.
- Company chooses the kinds; the person can mute the optional ones.
- Sending log for HR: sent, failed, why; retry without sending twice.
- Connection settings stored through the secrets crate; a "send a test" button.

Out (do NOT do here):
- SMS and messaging apps; approving from the email; marketing messages; a paid mail service.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Words of each email in both languages. |
| 1 | claude-db | Delivery log and choices. |
| 2 | claude-backend | SMTP through a maintained library · outbox job · templates · settings. claude-devops supplies the mail catcher for the demo. |
| 3 | claude-web | Settings page with test button and log · the person's choices. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/alerts/**, backend/bins/worker/**, backend/crates/settingshub/**
- web/src/modules/settings/**, web/src/modules/notifications/**, their mocks and i18n files

## How an HR person tries it (invented data only)
1. Enter the mail server and send yourself a test.
2. Submit a leave request: the manager's mailbox gets one email without the employee's name.
3. Open the link signed out: you sign in and land on that request.
4. Mute one kind: it stops. Turn the mail server off: the log shows the failure, and the in-app notice still arrives.

## States and error cases
- No email address: in-app only; HR sees how many people this affects.
- Wrong password or server down: retries with growing gaps, then one notice to HR.
- Person has left: nothing is sent.
- Many approvals at once: one email with the count.

## To check at the official source
- Sending personal data by email or outside the Kingdom: privacy law, counsel confirms. The minimal text is the safe default.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] A test renders every email with marked private values and proves none of them appears.
- [ ] The mail password is never returned by the API, logged or audited.
- [ ] One event is queued once per person, also after a worker restart; a possible repeat after a lost connection is shown in the log (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
