# First live run in a real browser — findings (2026-12-12, claude-orch)

Build: main `5a7fa7ae`, local demo on Windows 11 + Docker Desktop, Chrome through Playwright, synthetic data only.
Walked: all six demo users, every route of the menu (desktop 1366 px), the employee also at 390 px.

## Works end to end
- Sign-in of all six users; first TOTP enrolment + recovery codes (owner, HR).
- Leave: request → manager → HR → balance updated. Attendance correction approved. Experience letter: request → HR → PDF with QR.
- Payslip PDF (GOSI share checked by hand). December payroll run calculated. 8 reports open, 7 Excel files downloaded
  (the payroll report needs a run to be chosen first and was not exported).
- A plain employee gets 403 from the server on company pages. No page crashed.

## Findings
| # | Severity | Finding | Card |
|---|---|---|---|
| L1 | fixed here | `demo-up.sh` could not seed on Windows (path of `.env` under `MSYS_NO_PATHCONV`); `docker info` exits 0 with the engine off | T-0138 |
| L2 | fixed here | `api.exe` overflowed the 1 MiB Windows main-thread stack (debug build) right after start | T-0138 |
| L3 | BLOCKER for UAT | Users with TOTP (owner, HR) are asked for the code TWICE at every later sign-in: the LoA 1 flow asks for OTP but the token stays `loa1`, so the API steps up and Keycloak asks again. The same code is refused the second time (no reuse) and retries lock the account | T-0139 |
| L4 | BLOCKER for UAT | 390 px: every page is 120 px wider than the screen (top bar); content is cut off | T-0141 |
| L5 | high | The approvals inbox shows "المستخدم #7AA81DB4" instead of the employee's name: an approver cannot know whose request it is | T-0140, T-0141 |
| L6 | high | `manager.demo` sees the whole admin menu; about 20 entries end in "no permission" | T-0140, T-0141 |
| L7 | high | Manager: team calendar, balances, daily board and punches do not show the team (403 on `/v1/people/employees` and `/v1/people/org-units`) | T-0140, T-0141 |
| L8 | medium | Today board says "no alerts, 0 unread" while the bell shows 9+ | T-0140, T-0141 |
| L9 | medium | First load of Today after sign-in: 409 on `/v1/today/{documents,contracts,absences,alerts}` (seen once, HR) | T-0140 |
| L10 | medium | Demo has no punches in the current month: everyone is absent in December and the December run deducts it | T-0140 |
| L11 | medium | Experience letter for a woman uses masculine wording ("السيدة … سعودي الجنسية، قد عمل") | T-0140 |
| L12 | medium | Annual leave card: accrued 195.13 + 10, used 2, available 28, with no line that explains the difference | T-0140, T-0141 |
| L13 | low | Payslip PDF: allowance shown as the code `PHONE`, month as `2026-11` | T-0140 |
| L14 | low | Custody alert: "not confirmed for 3 days" for an item handed over months ago (shows the threshold, not the real days) | T-0140 |
| L15 | check | EOS liability report: EMP-0004 has wage 0.00 and entitlement 0.00 after 2 years and 7 months | T-0140 |
| L16 | low | Employee pages call `/v1/people/employees` and get 403 (attendance, letters): noise, no visible effect | T-0141 |
| L17 | fixed here | On Windows `demo-down.sh` left the old api running (stale process id). After down + up the new api could not bind, the old one answered with the old client secret, and nobody could sign in | T-0138 |

Second walk, same evening, visible Chrome, demo started from an empty database: employee, manager, HR and payroll parts passed. Owner account not walked the second time.
