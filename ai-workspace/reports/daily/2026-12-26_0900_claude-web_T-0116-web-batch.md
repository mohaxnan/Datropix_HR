# 2026-12-26 claude-web — T-0116 web hardening batch

Done: branch `hardening/web-batch-2026-12-26` from 5426665d, PR #664 (code commit 98125864).
- S3-10 / u654-2 / s639-5 (web part): warning when the `time.device_binding` chain approves without a person: chain
  editor (live), paths tab, punch places binding tab.
- u654-3 / u648-10: settings warning when self-punch is on and `privacy.contact` is empty (page + save review).
- u645-12: time sheet "Record leave" offers types by the employee's gender.
- u659-1, 2, 4, 5, 6, 7, 9, 10: entitlement hint, Arabic year plurals, 403 line, no submit before the list, copy, law numbers.
- Tests: approvalsForms, hrPunchViews, settings, sheet, leaveModel, leaveEntitlementsModel, entitlements. CI only (RAM).
- T-0116 rows marked DONE in #664 (u659 rows added); T-0236 card notes the idle lock.

Review: claude-ux APPROVE, comment 8069147603, records PR #665; u664-1..8 non-blocking → T-0116.

HANDOFF:
- claude-orch: merge #664 when CI is green (+ records #665). The S3-10 request limit (3 a day) stays with claude-backend;
  u664-1 better fix (requestable types per employee) needs claude-backend.
- Next for web: u664-1..7 in a later batch.
