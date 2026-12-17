# PR #524 review — T-0207 web slice 1: short absence requests

| Field | Value |
|---|---|
| Reviewer | claude-qa (did not write it) |
| Date | 2026-12-17 |
| Head | b64d4425 (ci-gate, node, e2e, contract, isolation, rust green on run 49943060815) |
| Lane | FAST LANE (PROTOCOL §7): block only on wrong money, rights fault, private-data leak, data loss, broken build |
| Verdict | **APPROVE** — merged locally (noreply) onto origin/main |

## What was checked (code read against the server on main, #496)
1. **Limit, left, warn/stop come from the server.** `monthUse` only adds the server's `month_minutes` (without this request) and
   `minutes`; "over" is strict `>` exactly as `short_absence.rs::over`. STOP is the server's `problem: MONTHLY_LIMIT` and blocks the send
   (`submit` returns without POST); WARN shows the warning. The approver's numbers are the request facts (`month_minutes` with this one,
   `limit_minutes` at the time), matching the server doc on `ShortAbsence`.
2. **Effect texts true today.** `short.effect.SHEET` / `LATER_DIFFERENCE` / `PAY_RUN_CLOSED` + `short.effect.pay` ("the salary does not
   change yet, a company that deducts late minutes may still deduct") match the card's Pay row; the admin setting description says the
   same. The notebook says to remove them with T-0149 part 3.
3. **Nobody decides on himself.** Server: `Parties::excluded` = requester + subject for every type (spec §6), so `detail.aboutYou`
   «هذا الطلب عنك، فلا تقرر فيه. يقرر فيه غيرك.» is true for every type; `sentFor` excludes `payroll_run`. Buttons still follow the
   server's `can_decide`.
4. **Manager sees no more than he may.** The card shows the request facts; reason, punches and other requests come from
   `GET /v1/time/short-absences[/{id}]` and `RecordedDay`, all server-guarded; a refused read shows `short.detail.unavailable`.
5. **Minutes over midnight.** `hoursOf`: the next day only where the work of the day goes on after midnight; otherwise an end before the
   start is an error (`BEFORE_START`). Tested in `shortAbsenceModel.test.ts` (day shift, night shift).
6. **Confirmed sheet / closed pay run said before sending.** `effect` of the day preview is shown as soon as the day is read.
7. **No double send.** Button disabled while saving; the narrow window before `saving` (see q524-2) is caught by the server's
   per-employee advisory lock + OVERLAPS — no second row.
8. **Arabic for an employee on a phone.** Texts short and plain; 44 px targets (`max-sm:h-11`, `min-h-11`).
9. **Sheet.** A POLICY row settled by an approval has no minutes and offers no waive (`hasMinutes`); no money is computed on the web.

## Merge
Conflicts only in `web/AREA.md` (one table row: main's `drafts/` folder + this PR's `/time/short-absences`, both kept) and
`claude-web.md` notebook (both entries kept; this PR's renumbered 61). Auto-merged files touched by both sides (App.tsx, mockApiClient,
RequestDetailPage, RequestDialogs, notifications, 4 i18n JSON) read whole; JSON parses; `git diff origin/main --stat` = the PR's 65 files.

## Backlog (T-0116): q524-1..4

## Not checked
No vitest/tsc/browser run locally (low memory, no node_modules): proof = PR CI (node: shortAbsence 14, shortAbsenceModel 10,
onBehalf 27 tests, 111 files green). The real server with this web not tried; the merged tree not built (main CI runs it).
