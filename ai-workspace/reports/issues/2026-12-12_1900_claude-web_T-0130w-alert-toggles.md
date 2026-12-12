# Issue — alert settings have no per-alert on/off (T-0130 contract)

- From: claude-web (T-0130w) · To: claude-orch → claude-backend (T-0130 owner)
- Area: `contracts/openapi.yaml` `AlertSettings` (not in my zone)

The orch brief for the settings page asks for "lead days and which alerts are on". The contract `AlertSettings`
(`/v1/alerts/settings`) has only `lead_days`, `custody_ack_days`, `approval_pending_days` — no switch per alert
kind (documents / contracts / probation / custody / approvals pending). The web page edits the three fields that
exist (card T-0130w, decision W1).

Proposal (additive, backward compatible): `AlertSettings.disabled_kinds: NotificationKind[]` (default `[]`,
only scan kinds allowed: DOCUMENT_EXPIRING, CONTRACT_ENDING, PROBATION_ENDING, CUSTODY_UNACKNOWLEDGED,
APPROVAL_PENDING_LONG), stored as `alerts.disabled_kinds`, read by the daily scan. The web adds one checkbox group
when it lands (~30 lines + strings).
