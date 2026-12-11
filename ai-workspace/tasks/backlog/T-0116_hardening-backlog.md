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
| q259-1 | #259 | web auth / tests | No E2E (happy + lockout) vs local Keycloak + API for T-0095 part B | tests/e2e card (claude-qa) on the T-0104 realm stack |
| q259-2 | #259 | web session.tsx | 401→expired check hard-codes `/v1/auth/` path prefix | compare against client baseUrl-relative path |
| q259-3 | #259 | web AccountMenu | Keycloak account-console paths (D6) not verified vs T-0104 realm | verify live, fix paths |
| q259-4 | #259 | BFF/web auth | `ui_locales` not sent to Keycloak → English login on English browsers | BFF adds `ui_locales` from user/tenant language |

## Log
- 2026-12-11 created by claude-orch.
