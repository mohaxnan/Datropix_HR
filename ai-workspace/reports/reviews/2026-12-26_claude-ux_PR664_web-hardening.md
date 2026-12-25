# claude-ux review: PR #664 (T-0116 web hardening batch 2026-12-26, claude-web)

- Head reviewed: `98125864` (branch `hardening/web-batch-2026-12-26`)
- One round, fast lane. Read from the diff only (`gh pr diff 664`) plus the head files and locales around it. Nothing built or run locally (RAM rule).
- CI at review time: guards, secret-scan, e2e green; node and rust still pending.

## Verdict: APPROVE (UX)

No blocker. Each flow still completes, and nothing misleads the user into a wrong write:
- The three binding warnings are information only. They block no save, and the rule matches the money guard (system approves, approves when overdue, skip on the last step). Draft paths are left out correctly (`chain.active`).
- The privacy-contact warning reads every setting (`state.data.settings`), not only the current section. So it shows on Attendance (where `time.self_punch.enabled` lives) and on General (where `privacy.contact` lives). The groups match the server (`tenancy::settings`). The link goes to `GENERAL?focus=privacy.contact`, which the existing focus-on-arrival code handles.
- Record leave in the time sheet now hides gender-limited types when the gender is unknown. The server refuses those types anyway (NOT_ELIGIBLE), so a wrong write is not possible (see u664-1 for the cost).

## Original findings: were they fixed?

| id | fixed? | how |
|---|---|---|
| u654-2 / S3-10 | yes | `approvesWithoutPerson`. Warnings appear in the chain dialog (live as steps change), on the paths tab, and on the punch places «ربط الجوال» tab. |
| u654-3 / u648-10 | yes | `privacyContactMissing` uses the unsaved values. The warning shows on both pages and again in the review dialog. |
| u645-12 | yes, with a gap | `typesForEmployee`. The gender is read from the employee record (u664-1). |
| u659-1 | yes | `earlyBelowLaw` covers an upgrade before 5 years that stays below 30. Tests added. |
| u659-2 | yes | ar plural forms سنة / سنتين / سنوات / سنة on `upgradeLine` and `termsUpgrade`. en has `_one` / `_other`. The test checks 1, 2 and 12. |
| u659-4 | yes | A 403 now shows a one-line «لا تملك صلاحية الاطلاع على استحقاق الإجازة لهذا الموظف.» |
| u659-5 | yes | `hideSubmit` stays on until the list has an active entitlement. With an empty list, «لا يوجد…» shows and no submit button. |
| u659-6 | yes | «(بعد تطبيق الحد الأدنى في نظام العمل)» and «الساري اليوم», in ar and en. |
| u659-7 | yes | «ثم {{upgradeDays}} يومًا بعد…». The value was renamed from `after` to `upgradeDays`. |
| u659-9 | yes | many/other now read «لن يتغير استحقاقهم» (style drift: u664-6). |
| u659-10 | yes | `LAW_VALUES` goes to every `t()` call that can render `BELOW_STATUTORY_MINIMUM`: the refusal banner, the field error, and the preview rows (u664-7). |

## Non-blocking findings → T-0116

1. **u664-1** `web/src/modules/time/sheet/useItemActions.tsx:222-231`: HR without `employee.read`, or when the employee read fails, gets `gender = undefined`, and every gender-limited type is dropped. Maternity, Iddah and paternity then cannot be recorded from the sheet, and nothing says why. Also, a record whose gender is `null` gets *every* type (`requestableTypes(types, null)`), which is the opposite of the "unknown → hide" rule. Suggest: when types are hidden, show one line («أنواع الإجازة الخاصة بالرجال أو النساء لا تظهر هنا لأن ملف الموظف غير متاح لك؛ سجّلها من صفحة الإجازات»), and treat `null` like `undefined`. Better still, ask claude-backend for the employee's requestable types on the balances answer, so the screen does not need the person read at all.
2. **u664-2** `packages/i18n/locales/ar/approvals.json` `chains.bindingAuto`: the three causes are named in other words than the on-screen choices. `moneyNote` on the same dialog quotes the real labels. Suggest: «في هذا المسار يُعتمد طلب ربط جوال جديد دون أن يراجعه أحد، بسبب «يعتمدها النظام تلقائياً»، أو «اعتماد تلقائي» عند التأخير، أو «تخطي» في الخطوة الأخيرة. عندها يُربط أي جوال جديد يُطلب ربطه، فلا يحمي الربط شيئاً. يلزم أن يعتمده شخص.» Make the same change in en.
3. **u664-3** `designer/PathsTab.tsx:89-90,149` and `DeviceBindingTab.tsx` `ChainAutoWarning`: «مسار منشور واحد على الأقل…» does not say which path. With several published paths, HR has to open each one. `DepartmentHeadNotice` already names its paths. Do the same here («…في المسار: {{names}}»). The binding-tab line could say the same.
4. **u664-4** `packages/i18n/locales/ar/admin.json` `settings.privacy_contact_missing.text`: it says the notice names "nobody" and then says it writes «الموارد البشرية في» + the company, which contradicts itself. It is also three clauses long. That fallback comes from the web card only (`me:punch.notice.contactFallback`). The server notice text is `للتواصل: {privacy_contact}`, so another client would show it blank. Suggest: «تسجيل الموظف حضوره بنفسه مفعّل، وجهة التواصل للخصوصية فارغة. لن يجد الموظف في إشعار الخصوصية بريدًا أو رقمًا يطلب منه نسخة بياناته أو تصحيحها أو إتلافها، بل «الموارد البشرية في» واسم الشركة فقط. أدخل بريدًا أو رقمًا داخليًا للموارد البشرية.» Make the same change in en.
5. **u664-5** `SettingsSectionPage.tsx:240`: the page warning appears and disappears as the toggle or the field changes. It is not in a live region, so a screen-reader user hears nothing until the review dialog. Acceptable because the review repeats it. Optionally render it inside a `role="status"` region. The General page has no link to the field it names, but the field is on the same page, so this is fine.
6. **u664-6** `packages/i18n/locales/ar/leave.json` `ent.recalc.refusedTitle_*`: one/two/few still read «لن يتغير / لن يتغيرا / لن يتغيروا», while many/other read «لن يتغير استحقاقهم». The grammar is right now, but the style drifts. Suggest a single pattern: «موظف واحد لن يتغير استحقاقه» / «موظفان لن يتغير استحقاقهما» / «{{count}} موظفين لن يتغير استحقاقهم».
7. **u664-7** `leave.json` `ent.refusal.BELOW_STATUTORY_MINIMUM`: the numbers are now filled in, but «بعد {{years}} سنوات» is not plural-aware. It is right for 5. If `LAW_AFTER_YEARS` ever becomes 1, 2 or 11+, it is wrong again. Low priority. If the law changes, add `count` and plural keys.
8. **u664-8** `upgradeLine_zero` / `termsUpgrade_zero`: «بعد 0 سنة» cannot be reached (the range is 1–50). This is harmless. Keep it for i18n completeness, no action.

## Notes
- Not checked at runtime: the `hideSubmit` prop on `FormDialog` and `peopleApi.getEmployee` typing (node CI covers them).
- The English copy of the new keys reads correctly. Arabic uses one term per idea: «منشور», «ربط الجوال», «جهة التواصل للخصوصية» and «تسجيل الموظف حضوره بنفسه» all match the existing labels.
