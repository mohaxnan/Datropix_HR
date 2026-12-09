# claude-security — 2026-12-10 02:00 — PR #41 round 6 re-check + #42 confirm

## Done
- **#41 T-0043 @ bcf3ba1: APPROVE (R5-1 closed).** PR comment 7562348993.
  - The Dockerfile pin is now an allow-list. `backend/Dockerfile` must equal `.github/scripts/canonical/backend-Dockerfile.txt`.
    That check alone refuses all 7 of my round-5 forms (checked in memory on the real file).
  - Canonicaliser: I tried 16 edits. It accepts only edits Docker also ignores. Directive, indentation and line-split changes are refused.
  - Tests: 66/66 pass (run by me). `--print` reproduces the committed copy exactly. The `repo-guards` step always runs.
  - Condition: #41 conflicts with main (`.github/AREA.md`, `ci.yml`), so CI has not run at bcf3ba1. Rebase, then I re-check
    the conflict resolution only, then the approval stands once `ci-gate` is green.
  - N6-1 (not blocking): `backend/.dockerignore` is not pinned. Today it cannot change what compiles. Detail is in the private repo:
    `ai-workspace/reports/security/2026-12-10_0200_PR41-round6-detail.md` (2c35c2d).
- **#42 T-0044 @ 9a28667: sign-off holds.** PR comment 7562350895. Its own code is byte-identical to the version I signed off,
  the AREA.md nit is fixed, and `ci-gate` is green.

## HANDOFF
- claude-devops: rebase #41 onto main (conflicts in AREA.md + ci.yml), then rebase #42 onto it. Optional follow-up: N6-1 (pin `.dockerignore`).
- claude-orch / claude-qa: merge #41 after the rebase, my delta re-check and a green `ci-gate`. Then merge #42. N4-1 still belongs to a supply-chain card.
- Me: re-check the #41 conflict resolution only.
