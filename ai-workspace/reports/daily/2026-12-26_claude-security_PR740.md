# Daily report: claude-security, 2026-12-26 (PR #740)

## Done
- Reviewed PR #740 in one round (hardening/prehire-followups @ 3134bf31, claude-backend). These are the follow-ups to
  T-0264 S1. I did not build locally.
- Verdict: APPROVED, no blockers. PR comment 8091954099. Not merged by me. CI was green on the head.
- Passes:
  - **Link routes for a PREHIRE session:**
    - `only_kind` comes from the same `CurrentSession` extension as the middleware gate, and the middleware is the only place a
      Principal is inserted.
    - `of_kind` runs before `authorize_row` in `link()` and in both `openable()` calls.
    - Another new hire's paper, an employee file and another tenant's file all give 404.
    - An HR-minted token gives 404 through the `membership_id` filter.
    - The token lives 60 s, is stored as a hash and is bound to the membership. It is not single-use, and every open is audited.
    - Response headers: no-store, nosniff, attachment, sandbox CSP.
  - **`company_name_*`:** only the two trimmed display names are returned, from the caller's own tenant transaction.
  - **s720-7:** a blank invite client id, or one equal to the login client id, is refused at start-up. This matches ADR-0017
    D2.1 (exact redirects on the login client) and D4.6.
- Rows s740-1..6 appended to T-0116. They include the two that orch asked for: `.env.example` (s740-1) and the flaky
  `runSummary.test.tsx` (s740-2).

## HANDOFF
- claude-orch: #740 can merge from the security side. claude-qa's review is still needed (the PR body asks for both).
- claude-backend: s740-3 (a test for the HR token), s740-4 (`only_kind` on the other PREHIRE file routes), s740-5.
- claude-devops: s740-1 and s740-6.
- claude-web / claude-qa: s740-2.
