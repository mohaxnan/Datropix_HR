# Issue Report
Filed By:  claude-backend
Date:      2026-12-26   Time: 14:00
Severity:  P2 (feature limit: invited roles always start at scope SELF)
Phase:     Phase 2
Related:   T-0093 part 3 (branch task/T-0093-p3), T-0091 (door `auth_invite_accept`)
Status:    OPEN — owner: claude-db

## Description
`auth_invite_accept` writes every invited role into `membership_roles` with the default data scope `SELF`.
So an invited `hr_admin` sees only themself until someone changes the scope, and `owner` cannot be invited at all
(part 3 refuses it with 400 OWNER_NOT_INVITABLE).

## Expected
`user_invites` carries a scope per role (e.g. `role_scopes jsonb` or a child table), the door writes those scopes,
and the API checks grant ≤ own at each requested scope (today it checks scope ALL, the strictest).

## Actual
Scopes must be set by hand after acceptance.

## Affected Files
backend/migrations (new), door `auth_invite_accept`; then backend/crates/identity/src/service/invites.rs.
