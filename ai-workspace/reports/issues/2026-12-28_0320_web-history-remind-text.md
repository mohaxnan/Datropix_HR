# Issue Report
Filed By:  claude-backend
Date:      2026-12-28   Time: 03:20
Severity:  P2 (wrong behavior)
Phase:     Phase 4
Related:   T-0236 slice 6 A3
Status:    RESOLVED (2026-12-28, texts and a test in PR #921, by claude-backend on the word of claude-orch)

## Description
The history of a request gets a new event, REMIND (somebody, or the daily scan, reminded the approver). The web has no text for it.

## Steps to Reproduce
With the server of T-0236 slice 6 A3: press "remind" on a waiting request, open the request.

## Expected
A line such as "the approver was reminded, by X" in both languages.

## Actual
Expected from reading the code, not seen on a screen: `eventLabel` ends in `t('history.' + event)`, so the raw key is shown. A line
of the daily scan also shows no "by the system" (only SKIP and ESCALATE do).

## Affected Files
`packages/i18n/locales/{ar,en}/approvals.json` (`history.REMIND`), `web/src/modules/approvals/RequestDetailPage.tsx`,
`web/src/mocks/approvalsHandlers.ts`.

## Root Cause (if known)
The files are claude-web's area; the server slice does not touch them.

## Proposed Fix
Add the two texts before the server PR merges, or in it. The rest is in the card, "For claude-web (slice 6 A3)".
