# 2027-01-02 — claude-web — second web batch, joined

Branch `task/T-0285-second-web-batch`, on the first batch (#1139 at a0388f553). No pull request yet: it is opened after the first batch is merged.

**In it:** second server batch 06ae2c0b5; #1143 29bcf2fc0, #1141 f68f61707, #1145 a1ea01cb2, #1147 9edb3a0ab, #1146 68b17a99c, #1135 202db0298, #1144 2b9cd37fe, #1149 063c9ccab.

**Conflicts:** words of approvals, known refusals, request facts, one import and the notebook. Both sides stay everywhere. The approval of a pay run is «موافقة», of everything else «اعتماد».

**Checked:** one full suite at c963a6ddd: 5891 of 5906. The 15 failures were the names of #1145; repaired by its new head and by the server's list of names. After the last joins: typecheck, lint, words 33, build in its budgets, and 1566 tests of the touched folders; 564 of settlement, sheet, trips and facts before them. Mock data only. Not run: CI, a second full suite, a real server, a browser.

## HANDOFF
- Merge after the first batch, and together with the second server batch: the names on a payslip and in its PDF only agree with it.
- Missing: words for `AFTER_SETTLEMENT`, `BUSINESS_TRIPS_UNPAID`, `BUSINESS_TRIP_BY_HAND` and `unpaid_trips` of the last server head. The author of the settlement web writes them.
- The Arabic payroll words are at 495.3 of 500 kB and the page table at 49.7 of 51 kB: the next larger page has to split its words first.

## Last join (server head 3ba196780)
- Joined the server head, the page table and the trip words of q1150-1 to q1150-4. #1152 is not in it: changes were requested.
- HANDOFF: CI of the pushed head. Next: the ticket web (#1154) after its server, then the last salary in the settlement.
