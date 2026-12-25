# Issue — T-0248 S3 (s592-5 web part): the request designer's help line for `leave_type_code = private`

- Raised by: claude-web, 2026-12-25, while building T-0248 S3 (leave types settings).
- For: claude-orch (lock decision), then whoever holds `web/src/modules/approvals/**`.

## What
T-0248 S3 asks for the s592-5 routing help in two places: (1) on a private leave type (DONE in the S3 PR, hint under
«نوع خاص»), and (2) "the same line in the request designer's help for that fact" (the `leave_type_code` fact of the
built-in `leave` request type, chain condition editor).

Part (2) lives in `web/src/modules/approvals/**` and `packages/i18n/locales/{ar,en}/approvals.json`, which are locked by
the ACTIVE card T-0236 (approvals parity). Not edited.

## Proposed text (same words as the leave type hint)
- ar: «طلبات الأنواع الخاصة تصل إلى سلاسل الموافقة بنوع private. لتوجيهها مثلًا إلى سلسلة للموارد البشرية فقط، اجعل الشرط «نوع الإجازة = private».»
- en: "Requests of private types reach approval chains as type private. To route them, for example to an HR-only chain, set the condition to leave type = private."

## Also noted (no action needed now)
- `LeaveTypeFloor` does not carry the law's `once_per_employment`, so the web cannot refuse "once per employment" inline;
  the server's `BELOW_STATUTORY_MINIMUM` on that field is shown under the box after Save. A contract field would let the
  form refuse it as it is typed (T-0116 candidate).
- The leave audience has no count preview (the approvals preview endpoint is per request type). A
  `POST /v1/leave/types/audience-preview` would give HR the same "applies to N employees" line (T-0116 candidate).
