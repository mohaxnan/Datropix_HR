# PHASE 7 — EXPANSION (parallel tracks)

> Status: DRAFT · Version 0.1 — 2026-12-07
> Each track gets its own detailed file (PHASE6A_…, etc.) before it starts.
> Tracks are independent and can run in parallel with separate agents.

## 6A — Government integrations
Mudad, GOSI, Qiwa, Muqeem. Based on knowledge/gov-integrations.md (Phase 0).
Gate: each integration tested in the provider's sandbox/test mode where available; failures
never block payroll — queued and retried with clear status to HR.

## 6B — QR paper forms
- PDF generation with Typst (Arabic), QR via `qrcode` crate — QR holds a random ID only
- Capture: Expo camera + document scanner (edge crop, deskew); desktop scanner → backend `rxing`
- AI reads fields as a draft → employee reviews and confirms (checkboxes preferred over handwriting)
- Background job queue so the user never waits
- Digital on-screen signature as the alternative where paper is not needed
Gate: wrong/unknown QR never files a document to the wrong employee or tenant.

## 6C — AI assistant
- Haiku-class model; tools: navigate to page, highlight element (driver.js), pre-fill form fields
- Final click always by the user (payroll & approvals especially)
- Runs with the user's own permissions; tool calls go through the same backend authorization
- Answers grounded in the system user guide only
Gate: red-team tests — assistant cannot submit, approve, or read data the user cannot.

## 6D — Migration from Jisr
- ONLY after Phase 0 legal review (T-0003, private) and lawyer sign-off
- Customer's API key with consent (read-only if available), never username/password,
  key not stored after migration, customer advised to revoke it
- Full Excel import with AI column mapping (fallback path)
- Migration summary (employees, balances, salaries) approved by the customer before go-live
- Free migration service run by our team
Gate: dry-run on a test dataset; summary totals reconcile to source.
