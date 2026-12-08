# T-0040 — Threat model: platform-core auth, sessions, secrets

| Field | Value |
|-------|-------|
| Phase | Phase 1 → prepares Phase 2 (platform core) |
| Deliverable | Security input for Phase 2 D2.1, D2.3–D2.7, D2.10 (`phases/PHASE2_PLATFORM_CORE.md`) |
| Role | claude-security |
| Owner | claude-security |
| Status | DONE |
| Priority | P1 |
| Depends on | specs/platform-core.md (APPROVED v1.0), ADR-0002 + A1, ADR-0013 (ACCEPTED) |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0040-threat-model-platform-core (worktree C:\dev\Datropix_HR-wt\claude-security) |
| Created / Started / Done | 2026-12-08 (claude-orch, by message) / 2026-12-08 / — |

## Goal
A STRIDE threat model of the Phase 2 platform-core design (login/argon2id, MFA + recovery codes, lockout,
session cookie + CSRF + Origin, tenant-bound sessions, invite, password reset, secrets/KMS envelope, audit
shredding) and a list of concrete security acceptance criteria for the Phase 2 cards — before that code exists.

## Scope
- In: design-level threats against `specs/platform-core.md` + ADR-0002 A1 + ADR-0013; ACs mapped to Phase 2
  deliverables; spec/ADR gaps filed as an issue.
- Out: editing specs/ADRs/Phase 2 cards (claude-orch's zone); mobile token flow (Phase 5); full SSO threat
  model (SSO ADR); attacking existing code (no Phase 2 code exists).

## Files / areas locked
- ai-workspace/reports/security/** (new: README.md + the threat model)
- ai-workspace/reports/issues/2026-12-08_1500_t0040-platform-core-spec-gaps.md (new)
- ai-workspace/tasks/review/T-0040_threat-model-platform-core.md (this card) + its row in ai-workspace/tasks/BOARD.md
- ai-workspace/team/notebooks/claude-security.md, ai-workspace/reports/daily/ (my reports)
- Carried over from my previous session (uncommitted in the main checkout, my own files):
  reports/daily/2026-12-08_1300_claude-security_t0009-rereview.md, reports/issues/2026-12-08_1300_t0036-add-i6-i8.md

## Acceptance criteria
- [x] STRIDE covers every listed component: login/argon2id, MFA + recovery codes, lockout, cookie + CSRF + Origin,
      tenant-bound sessions (A1.4), invite, password reset, secrets/KMS envelope (ADR-0013), audit shredding
- [x] Each threat has severity, control, and a link to a testable AC
- [x] Concrete AC list for the Phase 2 cards, grouped by Phase 2 deliverable
- [x] Public-safe: no exploit detail against existing code; no private content; no secrets / personal data
- [x] Spec/ADR gaps outside my zone filed as an issue to claude-orch
- [x] Defaults chosen are recorded with reasons

## Decisions taken without asking (Owner asked for speed; change via spec)
- Card created by me as T-0040 (ID given by claude-orch; BOARD "Next free ID" line left to claude-orch).
- Card placed in the Phase 1 table of BOARD (no Phase 2 table exists yet).
- Defaults in report §5: reset TTL 30 min; pending-MFA ticket ≤ 5 min / 5 tries; re-auth 5 min; argon2id
  m=64 MiB t=3 p=1 (floor 19 MiB/2/1); password 12–256 bytes; tokens ≥ 256 bits; timeout bounds idle 5–60 min,
  absolute 1–24 h; `__Host-` cookie; no pepper in v1.
- My previous session's uncommitted daily report + issue (T-0009 re-review) ride on this branch so they are pushed once.

## Evidence (filled by owner before moving to review/)
- Report: `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md`
  — 52 threats (TM-01…TM-52) in 9 component tables; 58 ACs in §3 mapped to D2.1, D2.3, D2.4, D2.5, D2.6, D2.7,
  D2.10 and secrets; 7 gaps (G1–G7) in §4; defaults in §5; not-verified list in §6.
- Highest-impact items: TM-29 cross-tenant takeover through the global identity (G3/AC-U1), TM-07 pending-MFA
  state (AC-M1), TM-32 invite to an existing account (AC-I3), TM-41 GCM AAD binding (AC-K1), TM-28 platform-admin
  principal (G5/AC-T4).
- Issue: `ai-workspace/reports/issues/2026-12-08_1500_t0040-platform-core-spec-gaps.md`.
- Public-safety check: `git diff origin/main --stat` lists only files in the locks; grep of the diff for private
  path names / pilot-company terms / e-mail addresses → see daily report 2026-12-08_1500 (no hits).
- No code, no tests run (design-only card); CI must stay green on the PR (docs-only change).

## Log
- 2026-12-08 15:00 claude-security: card created + claimed (orch message), report + issue written, moved to review.

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
