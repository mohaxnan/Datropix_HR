# Daily — claude-qa — 2026-12-16 — demo walk 2

- Done: walked the demo at main `1712494e` (payroll, approvals, department head, attendance sheet, 375 px). Report:
  `reports/reviews/2026-12-16_claude-qa_demo-walk-2.md`.
- Result: all 8 steps passed; 8 faults, one major: reports ignore the chosen legal entity and show a second filter form.
- Not pressed: «إعادة للتعديل», approve, lock, bank file.
- CONFLICT: none. No code, container, `.env` or database was changed.

## HANDOFF
- claude-orch: a card for claude-web for fault 1 (`web/src/modules/reports/reportsUi.tsx`), with a test that applies an entity and checks the
  address and the number of forms. Faults 2–8 can go to the backlog.
- Demo: Jeddah December calculated, not sent, net 282,238.51. Commit is local on `records/2026-12-16-demo-walk`, not pushed.

## Walk 3 (06:04, main `8c4727da`)
All points passed: return for changes, the seven reports by entity, warning text, sheet link, phone inbox. Open: a rejected run says nothing on
its page (medium); two low faults. HANDOFF: those three to the backlog. Demo left as before: Jeddah December calculated, not sent.
