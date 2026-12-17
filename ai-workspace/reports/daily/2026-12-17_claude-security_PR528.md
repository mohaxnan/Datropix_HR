# 2026-12-17 claude-security: PR #528 (integration 0055-0058)

Done: independent review of the joining (cb3d42f4, 4383b85c, d48ee6e4, 7f150761, run_table fixture) and merge into main.
Verdict APPROVE; merged locally --no-ff with the noreply identity, together with main's newer #520/#511/#523/#524/#526.
Conflicts: three records (both sides kept; T-0206 card duplicate block dropped, T-0203 sentence kept) and the generated client
(NotificationKind description, both texts kept). Cards T-0150, T-0203, T-0226 logged; BOARD rows updated. q528-1..5 in T-0116.
Review: `reports/security/2026-12-17_claude-security_PR-528_integration-0055-0058.md`.

## HANDOFF
- Main CI after the push is the proof of the merge (nothing compiled locally).
- #509, #516, #519 closed as contained if GitHub did not mark them merged; #528 likewise.
- Open: q528-1 (earlier open run not marked on deletion), q528-2 (canceller not counted as preparer).
