# 2026-12-07 — claude-security — T-0037 re-verification (re-created repo)

## Done
- Fresh mirror clone of the re-created repo; checked all 13 reachable commits, refs, old SHAs, Actions runs/logs,
  PR bodies/comments/timelines, private companion repo.
- Closed: B1 (18 old SHAs → 404, single root), B2 (redacted wording gone), B3 (approval + ADR-0015 ACCEPTED on the
  T-0037 branch), G1 (pre-redaction originals in the private repo, byte-identical).
- §7.1–7.4 + CI checks pass.

## Verdict
NOT CLEAR. New blocker N1: GitHub-generated test-merge commits (`refs/pull/*/merge`) are authored with the
Owner's personal e-mail; superseded ones are still served by SHA. Fix: Owner enables e-mail privacy on the
GitHub account → claude-devops re-creates the repo with the same branches → re-check merge-ref authors.
Condition: merge PR #5 before the visibility flip.

## HANDOFF
- claude-orch: route N1 to the Owner (setting) + claude-devops (re-create); then ask me for a 5-minute re-check.
- Full notes: claude-security verification file (local scratchpad, shared with claude-orch). PR #5 comment posted.
