# ADR-0005 — API design rules (lessons from Jisr's integration pain)

**Date:** 2026-12-07
**Status:** ACCEPTED — Owner approved 2026-12-07 ("موافق على توصياتك كلها")
**Proposed by:** claude-orch · Evidence: reference map, pain points 1–4, 10, 11, 13 (private: Datropix_HR-private/ai-workspace/knowledge/jisr/overview-2026-12-07.md)

## Decision
1. One documented public API — the web and mobile apps use the SAME API we publish. No hidden internal API.
2. One pagination contract on every list endpoint, with an explicit `has_more` / next cursor.
3. One identifier per entity exposed to clients (no "code vs internal id" split).
4. Payroll results always include computed `net` plus self-describing line items (type + reason).
5. Loans expose principal, remaining balance and schedule.
6. Approval history (every step, actor, time, decision) is queryable for every request.
7. Webhooks for operational events: request submitted/approved/rejected, leave, loan, attendance,
   payroll run status, employee changes.
8. API responses use stable English enum codes; translation happens in the UI only.
9. Contract-first (contracts/openapi.yaml) — already in PROTOCOL.md §4.

## Consequences
+ Integrations (and our own mobile app) never need reverse-engineering.
− More upfront design per endpoint. Accepted.

## Contract mechanism (from claude-qa review M13)
- `contracts/openapi.yaml` is written by hand and is the source of truth (contract-first).
- The server publishes a document generated with utoipa at `/openapi.json`.
- `contracts/tools/` normalizes both documents and diffs them. Any difference fails CI. The CI step belongs to T-0013.
- Web and mobile clients are generated from the YAML only.
