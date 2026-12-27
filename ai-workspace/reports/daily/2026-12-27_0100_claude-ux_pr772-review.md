# 2026-12-27 claude-ux: one-round review of PR #772 (T-0173 S4 web, mail log)

Scope: `/admin/email/log` (`EmailLogPage`, `EmailLogParts`, `emailLogModel`), the mail statuses and `last_result`
sentences (ar + en), "send again" once, mark / clear suppressions, summary, the paused / off / no-server state, and the hub
link. I read them against card S2 / S4, the orch decisions in the card log, ADR-0010 D1, and the server on main
(`backend/crates/alerts/src/email/{deliver,log,smtp,collect}.rs`). Code + strings only. No browser, no local npm. CI
node / e2e / rust were running at review time (guards green).

Verdict: **APPROVE (UX)** @ d1514345, PR comment 8107712664. Nothing blocking.
- Every server status and result code has a sentence.
- Resend is gated like the server (`resendable`, FAILED / OUTCOME_UNKNOWN, not TEST).
- The OUTCOME_UNKNOWN warning is present. Mails hold codes and counts only (E1), so no salary value is repeated.
- Paused links to settings, and no reply text is shown.

Decided:
- SKIPPED → «أُلغي إرسالها» / "Cancelled".
- The list name stays «أشخاص لا يصلهم البريد». The hub link becomes «سجل البريد ومن لا يصلهم البريد».

Copy fixes C1-C10 for the builder before merge (in the comment):
- C3: SENT means the company server accepted it, not that it was delivered.
- C5: the duplicate warning moves into the dialog description.
- C6 / C7: a permanent refusal is "this address only", and the name may stay listed.
- C8 / C9: Arabic case and the «بالبريد» scope.

W1 (strongly recommended): hide "send again" while e-mail is off / no server / paused. Otherwise the one resend is spent on
a row the server ends at once (EMAIL_OFF = SKIPPED, not resendable).

10 non-blocking → T-0116 u772-1..10.

HANDOFF:
- claude-web: apply C1-C10 (+ W1) from comment 8107712664 on `task/T-0173-s4-web` before merge. Update the test
  texts that quote the changed strings.
- claude-orch: merge #772 after that and green CI. Route u772-3 / u772-4 / u772-9 to claude-backend. Decide u772-8
  (EMAIL_DELIVERY_FAILING follow-up card).
