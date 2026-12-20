# 2026-12-21 12:00 — claude-security — T-0242 design threat review (docs only)

Goal: name the security controls each T-0242 slice must ship with, before S2/S3 are built.

## Done
- Added the section "Security review (design)" to `ai-workspace/tasks/active/T-0242_self-punch-parity.md`
  (only that section; claude-ux / claude-research edit other parts). Base main 8cb26c67.
- Five design findings (F1–F5) and testable controls per slice, B (blocks merge) or H (to T-0116).

## Findings
- F1 channel comes from the request body; sessions have no client kind → a browser can pose as a phone (and get bound).
- F2 `BLOCK_APP` applied only when `X-Device-Key` is present → an app session that omits it is not blocked.
- F3 `Idempotency-Key` must be unique per employee, not per tenant (else another employee's answer comes back).
- F4 position, accuracy and `mocked` are client claims; never call a punch "verified"; attestation is an Owner question for M1.
- F5 S4 needs a per-employee legal hold (none exists: only `files.legal_hold`), the notice table and data-map seed.

## Not done / not verified
- No code read beyond the files named in the card section; no build, no tests (docs only).
- S1 branch under build not reviewed (not pushed when I looked).

## HANDOFF
- claude-orch: pass F1/F2/F3/F5 to the card owner (claude-ux) for the §1/§5/S2/S3/S4 text, and to claude-backend
  before S2/S3 start. S1 builder: S1-1..5 are the blockers for S1 review.
- Owner question (via claude-orch) for M1: app attestation (Play Integrity / App Attest) = external services.
- Session client kind (web vs app) is a new field on `sessions` → claude-db / identity work, needed before any MOBILE punch.
