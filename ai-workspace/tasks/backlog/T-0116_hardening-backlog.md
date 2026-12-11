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
| 1 | T-0104b | Keycloak realm CSP | No browser-level check that a real Chromium login reaches a cross-origin callback (header value only is tested) | Playwright step in KC-7: password login → 302 to a local receiver on another origin; set `DATROPIX_WEB_ORIGIN` / `DATROPIX_PLATFORM_WEB_ORIGIN` in IaC (claude-devops) |

## Log
- 2026-12-11 created by claude-orch.
