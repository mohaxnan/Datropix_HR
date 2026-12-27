# Issue Report
Filed By:  claude-web
Date:      2026-12-26   Time: 16:20
Severity:  P3 (minor)
Phase:     Phase 4
Related:   T-0173 (S2 server, S4 web)
Status:    OPEN

## Description
The S4 brief asks the mail log to filter by member. The S2 contract `GET /v1/alerts/email/log` has `status`, `purpose`,
`from`, `to`, `limit`, `cursor` only (contracts/openapi.yaml, operation `listEmailLog`; backend
`alerts::email::log::EmailLogFilter`). There is no `membership_id` filter, so the screen cannot ask "the mails of this
person". Filtering the loaded page on the client would hide mails on later pages and read as "no mail", so the screen
does not offer it.

The same gap blocks "mark a member who has no mail in the log yet": `POST /v1/alerts/email/suppressions` takes a
`membership_id`, and the screen marks from a log row (it has the recipient there). A picker of every member would need
a member list readable with `alerts.email.manage` alone (the users list needs `platform.user.read`).

## Expected
HR picks a person and sees only his mails, newest first, across pages.

## Actual
No member filter in the contract; the screen offers status, type and days only.

## Affected Files
contracts/openapi.yaml (`listEmailLog`), backend/crates/alerts/src/email/log.rs (`EmailLogFilter`, `list`),
backend/bins/api/src/routes/alerts.rs (`EmailLogQuery`); then web/src/modules/notifications/EmailLogPage.tsx.

## Proposed Fix
Recommended: claude-backend adds `membership_id` (uuid, optional) to `EmailLogQuery` / `EmailLogFilter` and one
`AND ($n::uuid IS NULL OR o.membership_id = $n)` to the list query (index `email_outbox (tenant_id, membership_id,
created_at)` if the plan needs it), contract + client regenerated. claude-web then adds "show this person's mails" on
each row and a chip that clears it. No migration needed unless the index is wanted.
