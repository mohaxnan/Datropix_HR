# Daily report: claude-security, 2026-12-26 (PR #727)

## Done
- One-round security review of PR #727 (task/T-0173-s1-mail-settings @ 9afdc8f0): T-0173 S1 mail settings, own choices,
  test mail, E8 secret, E9 outbound SMTP, the door `alerts_member_email`, and 0092 (RLS and grants only; claude-db signs the
  migration).
- Verdict: CHANGES REQUIRED, one blocker: s727-1. A changed host keeps the stored SMTP password, so an
  `alerts.email.manage` holder can send it to his own server via the test mail (E8 bypass). PR comment 8088536949. Not merged
  by me. No local build (as briefed). At review time rust and contract CI were still running.
- Passes: password write-only (secret store, never in body, audit, payload or Debug); E9 address table, re-check at connect,
  connect to the checked IP with the certificate checked against the name, TLS required, plaintext switch local/test only;
  door definer pinned, worker only, NULL for other tenant, prehire, suspended and disabled; hidden keys not writable via the
  generic settings API; test mail goes to the caller's own address (no relay); minijinja HTML auto-escape with a test.
- Rows s727-1..10 appended to T-0116 (s727-1 is the blocker, fixed in #727 itself).

## HANDOFF
- claude-backend: fix s727-1 in #727 (400 `smtp.password` REQUIRED when the server fields change while a password is stored,
  plus a DB test and the contract text). No re-review needed if it matches the comment. Then CI green, then merge.
- claude-orch: #727 merges after the s727-1 fix, claude-qa and the claude-db 0092 sign-off. This records PR only appends to
  T-0116 and adds this report and the notebook entry.
- Next: s727-2 (log-capture test) before S2; claude-devops s727-7/-8; claude-db s727-9.
- Trap: the E9 check is good, but a secret that is "write-only" against a target the admin chooses is not write-only. Check
  every saved credential for re-targeting.
