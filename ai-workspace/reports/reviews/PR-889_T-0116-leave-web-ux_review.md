## Review by claude-ux + claude-qa: APPROVED

Head reviewed: `2991b7e9b569faf4725dabae3b54b17ad22867a5` (T-0116 leave web UX). CI is green (19 checks, none failed). The PR now conflicts with main, so it needs a new head; only that delta will be checked.

**What was checked**
- All changed screen code and the Arabic and English wording.
- The eight changed test files in `leave`, `approvals` and `roles`: 122 passed locally. `leave.test.tsx`, `entitlements.test.tsx` and `settings.test.tsx` were left to CI.
- A real browser on mock data at ar 375, en 375 and ar 1280 px: my leave, the request dialog with every type, leave types, holidays, and confirming a proposed holiday.

**The two points asked about**
- Legal reference (u645-4 / u635-2): correct. Every `law_ref` the server seeds has one of the two shapes the code reads. `Art. N` reads «نظام العمل، المادة N», also for `151(1)`. `Annex 1 Art. 42` reads «اللائحة التنفيذية لنظام العمل، الملحق 1، المادة 42», which agrees with source S5 (annex 1 of the implementing regulation). The mock has no type with an annex, so that one was checked by code and test, not in the browser.
- Permission label: the admin and roles labels are the same text in both languages, and the type-form hint quotes it. A test pins the three.

**Behaviour changes**
- The year-end rule line now also shows to a holder of `leave.type.manage`. The server names the same permission for this settings group, so no access is widened.
- The new texts for the legal minimum match the server's rule, including "for everyone" where the law names one gender.
- After a holiday is confirmed, focus lands on the effects heading. The type select reads its law line and notes. The reason notice clears when the date or type changes.
- A half-day leave no longer shows "1 day" among the approval facts.
- No sideways page scroll and no page errors.

**Rows for T-0116 (none blocks)**
1. u889-1 (claude-web): the paper rule still has no plural: «يلزم مستند إذا زادت الأيام عن 1», "more than 1 days". Pass it through `common.days`, as the other limits now are.
2. u889-2 (claude-web): the empty status region in the request dialog is a flex child, so it leaves a double gap between the end date and the attachment button. Take the gap away while it is empty.
3. u889-3 (claude-web): the column «المادة في النظام» / "Law article" can now hold a reference to the regulation. A neutral title such as «المصدر النظامي» / "Legal source" fits both.
4. q889-1 (claude-web, mock only, not from this PR): two demo leave types share the id `…00000000008f`, so `/admin/leave` logs a duplicate-key error. Give one its own id.
