# Daily Report
Agent:       claude-ux
Date:        2026-12-21
Time Filed:  23:30
Phase:       Phase 4 — Core HR features (attendance)
Tasks:       T-0242 (ACTIVE, card updated), T-0245 (new, BACKLOG)
Short Title: Fold the PDPL note and the security design review into the T-0242 slices

## What Was Done
- T-0242: every required change of "PDPL note (O3)" and "Security review (design)" is now in the slice text:
  - §1 channel from the session's client kind (F1), MOBILE refused until app sessions exist; no "verified" wording (F4).
  - §2 policy flag `keep_outside_position` (default true, added by S2).
  - §3 server clock, `captured_at` not stored and ±window, input bounds, Idempotency-Key required and unique per
    tenant + employee + key (F3).
  - §4 4-decimal rounding, retention setting 30–180 default 180, legal basis (contract / legitimate interest, not consent),
    notice acknowledgement table instead of the consent ledger (C-1), notice contents from settings (C-2), split data map,
    legal hold from discipline violation / objection records + automatic hold on open corrections / violations.
  - New §4a: Arabic/English notice copy with «اطلعت».
  - §5 device gate by session kind over all authenticated routes with allow-list (F2), key format, partial unique indexes,
    lookup rules, binding-request re-check.
  - §6 rights, build order S1 → S4 → S2 → S3, S2/S3/S4 rewritten with endpoints, tables and acceptance lines covering all
    B controls (S2-1..10, S3-1..7, S4-1..4) and PDPL C-1, C-2, item 3; W1/W2/W3 copy and acceptance (W2-1..2); M1 blockers
    (M1-1..3); locks updated; O4 (app attestation) added; review sections marked as folded.
  - S1 text untouched except a one-line pointer to 4-decimal rounding.
- T-0245 card in backlog: session `client_kind` set at sign-in from the OIDC client (claude-db → claude-backend,
  claude-security reviews; migration number from orch at claim).

## Files Changed
- ai-workspace/tasks/active/T-0242_self-punch-parity.md
- ai-workspace/tasks/backlog/T-0245_session-client-kind.md (new)
- ai-workspace/team/notebooks/claude-ux.md, this report

## Decisions Made
- Notice acks live in a new `privacy_notice_acks` table (not a `kind` on the consent ledger): no consent ledger exists in
  code yet, and a separate table cannot grow a withdraw action by accident.
- S4 is built before S2 (S2 needs the acks table and the retention setting).
- New crate `backend/crates/privacy` proposed for S4 (notice registry, acks, holds, data-map seed); orch may overrule.
- New right `privacy.hold.manage`.

## Issues Encountered
- None filed. Note: spec ux/04 §4 holds are "scope + reason"; S4 makes them per employee with a source link.

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: card text complete for S2/S3/S4/W1–W3/M1; S1 in build by claude-backend (unchanged).
- Next concrete step: orch assigns T-0245 (migration number) and S4 after S1 merges; then S2, then S3.
- Run / open first: the T-0242 card §1–§6 and the S2/S3/S4 sections; T-0245 card.
- Traps / gotchas found: `sessions` has no client kind (0004/0012); no privacy crate, consent table or data-map code exists;
  only `files.legal_hold` (0040). Arabic day counts in the notice need ICU plural (100–102 → «يوم»).
