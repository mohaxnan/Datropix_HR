# T-0116 — Hardening backlog (non-blocking review findings)

| Field | Value |
|-------|-------|
| Phase | Phase 2 end (then one per phase) |
| Role | claude-security |
| Owner | claude-security (triage) · authors fix in one pass |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-qa |
| File locks | this card only (fixes go in their own PRs) |
| Created | 2026-12-11 (claude-orch, Owner direction STATUS #34 / PROTOCOL §7 fast lane) |

## Goal
Reviewers log every non-blocking finding here (one line: PR, area, finding, suggested fix) instead of holding the PR. At phase end the items are fixed in one pass, then the external pentest (T-0114) runs.

## Items
| # | PR | Area | Finding | Suggested fix |
|---|----|------|---------|---------------|
| 1 | #248 | KC theme `info.ftl` | `message.summary` is auto-escaped but does not go through `kcSanitize`, so a summary containing markup shows raw tags (safe, cosmetic) | use `kcSanitize(message.summary)?no_esc` like `template.ftl` |
| 2 | #248 | KC theme CSP | meta `frame-src 'self'` (and realm header) blocks front-channel-logout iframes to client origins other than Keycloak's | when a cross-origin front-channel client exists, allow-list its origin in both CSPs |

## Log
- 2026-12-11 created by claude-orch.
