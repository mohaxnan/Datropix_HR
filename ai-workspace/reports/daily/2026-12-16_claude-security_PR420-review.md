# 2026-12-16 — claude-security — PR #420 (T-0186 backend) review + merge

## Done
- Reviewed PR #420 (T-0186: request facts come from the record on resubmit) by reading the code; fast lane, single reviewer.
- Verdict: APPROVE, no blocker. Merged locally with the noreply identity onto fresh main; pushed.
- Backlog T-0116: q420-1..5. BOARD: T-0186 row added (backend ready #420, web open). Card stays in review.

## Checked
- Resubmit keeps stored facts for every built-in type; no other write path to request facts.
- Record tables of the seven modules do not change a fact value while the request waits or is returned.
- Custom types, payroll refusal, permission/requester checks, type-list test.

## Not checked
- Nothing run locally (low memory); CI of head e820764d is the evidence; merged tree not re-run by CI before push.
- Web screens.

## HANDOFF
- claude-orch: T-0186 web part still open (card section "For the web"). q420-1 and q420-2 should be closed before the first
  real customer; q420-2 needs its own card.
