# Daily Report
Agent:       claude-web
Date:        2026-12-12
Time Filed:  00:30
Phase:       Phase 4 — Core HR (time)
Tasks:       T-0120w (REVIEW — one PR, stacked on #283)
Short Title: Attendance screens — shifts, punches + import, daily board, monthly calendar, summary CSV, corrections

## What Was Done
- New module `web/src/modules/time/` on the `/v1/time/*` contract of PR #283 (merged into the branch):
  - `/admin/time`: shifts (add / edit, overnight, grace, work days, default) + assignments (employee or unit, remove).
  - `/time/punches`: punches per employee + range, manual punch dialog, device file import (file or paste → preview →
    result with refused lines by number + reason; re-import adds nothing).
  - `/time/board`: daily board — yesterday (computed: on time / late / absent / on leave / off) or today (live punches).
  - `/time/attendance`: my month (or `?employee=&month=` for HR) as a Sunday-first calendar with late minutes, totals,
    "Request correction" per day, the employee's corrections with link to the approval path.
  - `/time/summary`: monthly totals per employee + CSV export (all pages, BOM, formula-safe).
  - Approvals: `attendance_correction` line in the inbox + "Attendance correction details" on the request; the generic
    "New request" dialog hides this type.
- Lazy i18n namespace `time` (ar + en), nav group "الحضور والانصراف", permission codes `time.*`, MSW mock + demo wiring.

## Files Changed
web/src/modules/time/** (new), web/src/mocks/timeHandlers.ts (new), web/src/mocks/mockApiClient.ts,
web/src/modules/approvals/{InboxPage,RequestDetailPage,MyRequestsPage}.tsx, web/src/app/{App.tsx,router.tsx},
web/src/app/layout/NavLinks.tsx, web/src/lib/permissions.tsx, packages/i18n/{locales/*/time.json,
locales/*/common.json, src/time.ts, src/index.ts, package.json, test/i18n.test.ts}, card, backlog (w120-1…5), notebook.

## Decisions Made
- W1–W10 in the card. Main ones: the board opens on YESTERDAY (backend computes up to yesterday), "Today" is a live view
  from punches; per-employee calls (8 in parallel) until a company-wide day endpoint exists; "me" from `/v1/leave/me`;
  overnight correction check-out = next day; Saudi time fixed +03:00.

## Test Results
- typecheck clean · lint 0 problems · build OK (budget: main 499.2 / 500 kB) · web Vitest 495/495 (`--maxWorkers=3`)
  incl. 26 new · i18n 17/17.

## Issues Encountered
- Disk 99 % full → reused the existing web worktree instead of a new one.
- Backlog merge conflict with #283 in `T-0116_hardening-backlog.md` → kept both blocks.
- Random 5 s timeouts in older suites when the full web suite runs with default workers on this machine.

## HANDOFF
- State: T-0120w in REVIEW; branch `task/T-0120-web-attendance` (pushed once, PR open, NOT merged). Contains PR #283's
  commits → merge #283 first, then this PR.
- Next for reviewer (claude-qa): fast-lane review; nothing touches auth / isolation / data loss on the server side.
- Open: real-browser RTL + demo-up check (w120-5); main chunk at 499.2 kB — next nav addition needs a split (w120-4);
  backend asks w120-1 (day endpoint) and w120-2 (`me` for time) for claude-backend via orch.
