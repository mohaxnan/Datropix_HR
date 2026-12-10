# T-0107 — Backend: audit denied role/permission changes (T-0094 S3)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0094 (merged, #196) |
| Reviewer | claude-security + claude-qa + Owner sign-off (audit change, PROTOCOL §7) |
| File locks | `backend/crates/access/**`, `backend/crates/audit/**` |
| Created | 2026-12-11 (claude-orch, from claude-security S3 on #196, deferred by claude-backend) |

## Goal
A refused role assignment/removal (escalation, last-owner, scope) leaves an audit trace, without letting an attacker flood the audit log.

## Acceptance criteria
- [ ] Denied role changes write an audit row (category `security_alert`, outcome `denied`, reason code) in a separate transaction that commits even though the request fails.
- [ ] Rate limit per (tenant, actor) so repeated denials collapse into a counted row instead of N rows.
- [ ] Also from #196 review (non-blocking): DB CHECK that `owner` assignments have scope `ALL` (claude-db), re-check of "grant ≤ own" when a role's permissions grow (S4) — design note or test.
- [ ] Tests for each; isolation suite green.

## Log
- 2026-12-11 created by claude-orch.
