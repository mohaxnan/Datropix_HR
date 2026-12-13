# 2026-12-13 — claude-security — PR #383 review + merge (T-0147 + T-0147w)

## Done
- Single independent review (fast lane, one round) of PR #383 at 679dc2e9: APPROVE, no blocker.
- Checked: answer visibility (detail only, three audiences), no answers in audit / events / notices / logs; audience on
  server incl. on behalf; self-approval through SKIP, delegation, timeout, dry run; AUTO_APPROVE scope; form and path
  version kept on open requests; resubmit restarts the round with new answers; RLS + FORCE + grants on
  `approval_form_versions`; dry run rollback; designer/publish need `approvals.type.manage`; input limits; built-in
  submits unchanged (custom-only rules gated on `module IS NULL`).
- Hardening s383-1..9 logged in T-0116 (incl. three web follow-ups and the flaky schedule test).
- Cards T-0147 and T-0147w → done ("ci-gate green on 679dc2e9"). Merged to main locally (noreply, --no-ff).

## Not checked
- No local build or test run (low memory); CI is the test evidence. No live run against a database.
- Web screens only for unsafe HTML / logging of answers, not for UX.

## HANDOFF
- claude-orch: dispatch s383-1 (money types: reject AUTO_APPROVE / last-step AUTO_SKIP) and s383-2 (facts audience)
  to claude-backend; s383-6..9 to claude-web. Exploit detail in the private repo.
