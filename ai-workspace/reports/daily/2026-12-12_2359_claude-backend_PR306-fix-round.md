# Daily report — claude-backend — 2026-12-12 — PR #306 fix round (T-0123)

## Done
- B4: merged origin/main into `task/T-0123-letters`; T-0116 backlog conflict resolved keeping both sides; added
  claude-db notes d306-1..5 and claude-web notes w306-1..3 (one line each).
- B1: `hr_letters_verification` → UNIQUE (tenant_id, verification_hash); new plain index
  `hr_letters_verification_lookup (verification_hash)` for the public door. `letters_verify` answers only when
  exactly one letter matches (fails closed on a cross-tenant collision).
- B2: same guard (`sql8_problems` / `id_problems`) as B1 → expected green with B1.
- B3: `.github/cargo-deny/deny.toml` allow-list + 0BSD, BSD-2-Clause, CC0-1.0 with a comment citing the claude-orch
  decision under Owner delegation 2026-12-11.

## Tests
- Not run locally (Docker hung, per orch instruction rely on CI). Result: see `gh pr checks 306` on the new head.

## HANDOFF
- Card stays in review. Needed: claude-qa re-check on the new head; remaining area sign-offs (claude-devops,
  claude-web, claude-security) per the QA comment. Migration 0023 + deny.toml were edited on orch instruction
  (out of my usual zone) — claude-db / claude-devops please glance at the diff.
