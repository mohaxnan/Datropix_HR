# 04 — Privacy center (PDPL)

> Card T-0039 · Source: specs/platform-core.md §4 (privacy center), §12 · domain-model.md §1 (ConsentRecord,
> DataMapEntry, RetentionRule/LegalHold, DataSubjectRequest, DisclosureLog, SubProcessor, SecurityIncident) ·
> knowledge/pdpl-checklist.md (IN REVIEW — expert verification pending) · Conventions: README.md
> Roles: the tenant is the **controller**; we are the processor and give the tools (pdpl-checklist §3). Access:
> OWNER (all tabs). HR_ADMIN: DSR tab only by default (assumption A1 below — claude-security/claude-orch to confirm).
> Legal wording in this file is UI wording, not legal advice; anything marked **[DRAFT]** depends on SDAIA drafts.

## Layout
```
┌ مركز الخصوصية ─────────────────────────────────────────────────────────────┐
│ ┌ ملخص ────────────────────────────────────────────────────────────────────┐│
│ │ طلبات أصحاب البيانات المفتوحة: 2 (1 يقترب موعده)  · حوادث مفتوحة: 0      ││
│ │ تجميد نظامي فعّال: 1 · آخر تحديث لقائمة المعالجين الفرعيين: 01 ديسمبر 2026 ││
│ └──────────────────────────────────────────────────────────────────────────┘│
│ تبويبات: طلبات أصحاب البيانات | الموافقات | خريطة البيانات | الاحتفاظ والتجميد | │
│          سجل الإفصاح | المعالجون الفرعيون | الحوادث الأمنية                  │
└──────────────────────────────────────────────────────────────────────────────┘
```
The summary row counts are links to the filtered tab. DSRs first: it is the only tab with a legal clock.

## Common states (all tabs)
| State | Behavior |
|-------|----------|
| Loading | Summary skeleton + table skeleton per tab (tabs load lazily) |
| Error | Pattern per tab |
| Denied | Tab hidden if no permission; deep link → README Denied. Summary shows only counts the user may see |
| Empty | Per tab below |

---

## 1. Data-subject requests — `/privacy/requests`
Clock: **30 days**, extendable by **30 more** with notice and reasons (pdpl-checklist §4, IR 3(1)(a)).
Alerts at day 20 and day 28 (**[DRAFT]** S5). Identity verification before acting (IR 3(1)(c)-(d)).
```
[ تسجيل طلب ]                    الحالة ▾  النوع ▾
النوع      صاحب البيانات        استُلم         الموعد النهائي         الحالة
نسخة       موظف (اسم تجريبي)    01 ديسمبر 2026  31 ديسمبر 2026 · باقي 23 يوماً   قيد المعالجة ›
تصحيح      …                                   ⚠ باقي يومان               بانتظار التحقق ›
```
Request detail: subject · type · channel received (بريد / تطبيق / رسالة نصية / حضوري / أخرى) · identity verified (who,
when) · deadline (with extension info) · timeline of status changes · actions by type:
- ACCESS / COPY (وصول / نسخة) → [إنشاء ملف البيانات] (export from data map; spec §12) → review screen that lists
  what is included and flags third-party data to redact → [اعتماد وإرسال].
- CORRECT (تصحيح) → link to the record + note; restriction while checking.
- DELETE (إتلاف) → shows retention rules + legal holds that block deletion per field; result = what was deleted,
  anonymized, or kept (with the legal reason).
- [تمديد المهلة 30 يوماً] (once; requires a reason that is sent to the subject) · [رفض الطلب] (reason required).

| Key | Arabic | English |
|-----|--------|---------|
| privacy.title | مركز الخصوصية | Privacy center |
| privacy.tab.requests | طلبات أصحاب البيانات | Data-subject requests |
| privacy.dsr.new | تسجيل طلب | Log a request |
| privacy.dsr.type.access / copy / correct / delete | الاطلاع على البيانات / نسخة من البيانات / تصحيح البيانات / إتلاف البيانات | Access / Copy / Correction / Deletion |
| privacy.dsr.col.subject / received / due / status | صاحب البيانات / تاريخ الاستلام / الموعد النهائي / الحالة | Data subject / Received / Due / Status |
| privacy.dsr.days_left | باقي {days, plural, zero {أقل من يوم} one {يوم واحد} two {يومان} few {# أيام} many {# يوماً} other {# يوم}} | {days, plural, =0 {Less than a day} one {# day} other {# days}} left |
| privacy.dsr.overdue | متأخر عن الموعد {days, plural, one {يوماً واحداً} two {يومين} few {# أيام} many {# يوماً} other {# يوم}} | {days, plural, one {# day} other {# days}} overdue |
| privacy.dsr.status.received / verifying / in_progress / extended / completed / rejected | مستلم / بانتظار التحقق من الهوية / قيد المعالجة / مُدّدت المهلة / مكتمل / مرفوض | Received / Verifying identity / In progress / Extended / Completed / Rejected |
| privacy.dsr.channel | قناة الاستلام | Received via |
| privacy.dsr.verify | تأكيد التحقق من الهوية | Confirm identity verified |
| privacy.dsr.verify_help | تحقّق أن مقدم الطلب هو صاحب البيانات نفسه (أو مفوّض عنه) قبل أي إجراء. | Make sure the requester is the data subject (or authorised for them) before taking any action. |
| privacy.dsr.export | إنشاء ملف البيانات | Generate data file |
| privacy.dsr.redact_note | راجع الملف: أي بيانات تخص أشخاصاً آخرين يجب حجبها قبل الإرسال. | Review the file: any data about other people must be redacted before sending. |
| privacy.dsr.approve_send | اعتماد وإرسال | Approve and send |
| privacy.dsr.extend | تمديد المهلة 30 يوماً | Extend by 30 days |
| privacy.dsr.extend_reason | سبب التمديد (يُرسل لصاحب الطلب) | Reason for the extension (sent to the requester) |
| privacy.dsr.extend_used | تم استخدام التمديد لهذا الطلب. | This request has already been extended. |
| privacy.dsr.reject | رفض الطلب | Reject request |
| privacy.dsr.blocked_by_hold | لا يمكن إتلاف هذه البيانات: عليها تجميد نظامي «{hold}». | This data can't be deleted: it is under the legal hold "{hold}". |
| privacy.dsr.blocked_by_law | تُحفظ هذه البيانات حتى {date} بموجب قاعدة الاحتفاظ «{rule}». | This data is kept until {date} under the retention rule "{rule}". |
| privacy.dsr.empty | لا توجد طلبات من أصحاب البيانات. عند وصول طلب بالبريد أو غيره، سجّله هنا ليبدأ احتساب المهلة. | No data-subject requests. When one arrives by email or any other way, log it here to start the clock. |

RTL/A11y: "باقي N يوم" is text + icon (⚠ under 10 days, danger at ≤ 2 or overdue) — never color only; deadlines
show both calendars in the detail; the due column sorts by date, default ascending (most urgent first).

## 2. Consent ledger — `/privacy/consents`
Read-only ledger (ConsentRecord): subject · purpose · text version (link to the exact text shown) · granted at ·
withdrawn at · channel. Filter by purpose and status. Withdrawal happens in the subject's own app (Phase 5) or
by an admin on the subject's behalf with a reason (audited).
| Key | Arabic | English |
|-----|--------|---------|
| privacy.tab.consents | الموافقات | Consents |
| privacy.consent.col.purpose / version / granted / withdrawn | الغرض / نسخة النص / تاريخ الموافقة / تاريخ السحب | Purpose / Text version / Granted / Withdrawn |
| privacy.consent.status.active / withdrawn | سارية / مسحوبة | Active / Withdrawn |
| privacy.consent.withdraw_on_behalf | سحب الموافقة نيابةً عن صاحبها | Withdraw on the person's behalf |
| privacy.consent.withdraw_effect | سيتوقف هذا الاستخدام للبيانات فوراً، وسيتم إبلاغ الأنظمة التي استلمتها. | This use of the data stops immediately, and the systems that received it will be notified. |
| privacy.consent.empty | لا توجد موافقات مسجلة. معظم بيانات الموارد البشرية لا تحتاج موافقة لأنها مبنية على عقد العمل أو النظام. | No consents recorded. Most HR data doesn't need consent because it is based on the employment contract or the law. |

## 3. Data map — `/privacy/data-map`
Read-only table generated from the data map (DataMapEntry): entity · field · class (شخصية / حساسة / عادية) ·
purpose · legal basis (عقد / نظام / موافقة / مصلحة مشروعة / مصلحة حيوية) · retention rule · recipients · stored in
(KSA). Grouped by entity, searchable. [تنزيل سجل أنشطة المعالجة] is **not** designed (ROPA export is a later card).
| Key | Arabic | English |
|-----|--------|---------|
| privacy.tab.data_map | خريطة البيانات | Data map |
| privacy.map.intro | ما البيانات الشخصية التي يحفظها النظام، ولماذا، وعلى أي أساس نظامي، وإلى متى. | Which personal data the system keeps, why, on what legal basis, and for how long. |
| privacy.map.class.pii / sensitive / normal | بيانات شخصية / بيانات حساسة / بيانات عادية | Personal / Sensitive / Ordinary |
| privacy.map.basis.contract / law / consent / legitimate_interest / vital | عقد العمل / التزام نظامي / موافقة / مصلحة مشروعة / مصلحة حيوية | Employment contract / Legal obligation / Consent / Legitimate interest / Vital interest |
| privacy.map.stored_in | مكان الحفظ | Stored in |
| privacy.map.empty | لم تُعرَّف عناصر في خريطة البيانات بعد. | No data-map entries defined yet. |

## 4. Retention & legal holds — `/privacy/retention`
Two sections. Rules: data class · period · action (حذف / إخفاء الهوية) · next run · last run result. Holds:
scope · reason · placed by · until · [رفع التجميد]. Retention job skips held records (spec §12) — the rule row shows
`privacy.retention.skipped` after a run.
Placing a hold: dialog (scope, reason required, until optional) → confirm → audited. Removing a hold needs a reason.
| Key | Arabic | English |
|-----|--------|---------|
| privacy.tab.retention | الاحتفاظ والتجميد | Retention & holds |
| privacy.retention.rules / holds | قواعد الاحتفاظ / التجميد النظامي | Retention rules / Legal holds |
| privacy.retention.col.class / period / action / next_run / last_run | فئة البيانات / مدة الاحتفاظ / الإجراء بعدها / التشغيل القادم / آخر تشغيل | Data class / Retention period / Then / Next run / Last run |
| privacy.retention.action.delete / anonymize | حذف / إخفاء الهوية | Delete / Anonymize |
| privacy.retention.skipped | تم تخطي {n, plural, one {سجل واحد} two {سجلين} few {# سجلات} many {# سجلاً} other {# سجل}} بسبب التجميد النظامي. | {n, plural, one {# record} other {# records}} skipped because of a legal hold. |
| privacy.hold.add | إضافة تجميد نظامي | Add legal hold |
| privacy.hold.reason | سبب التجميد (مثل: قضية عمالية منظورة) | Reason (for example: a pending labour case) |
| privacy.hold.until | حتى تاريخ (اختياري) | Until (optional) |
| privacy.hold.effect | لن تُحذف السجلات المشمولة أو تُخفى هويتها حتى يُرفع التجميد. | Covered records won't be deleted or anonymized until the hold is lifted. |
| privacy.hold.lift | رفع التجميد | Lift hold |
| privacy.hold.empty | لا يوجد تجميد نظامي فعّال. | No active legal holds. |

## 5. Disclosure log — `/privacy/disclosures`
Read-only (DisclosureLog): when · recipient (e.g. ClickUp, Google Drive, a government body) · data classes ·
purpose · legal basis. Filter by recipient and date. Empty: `privacy.disclosure.empty`.
| Key | Arabic | English |
|-----|--------|---------|
| privacy.tab.disclosures | سجل الإفصاح | Disclosure log |
| privacy.disclosure.intro | كل مرة تُرسل فيها بيانات شخصية إلى جهة أو نظام خارجي. | Every time personal data is sent to an outside party or system. |
| privacy.disclosure.col.recipient / classes / purpose / basis | الجهة المستلمة / فئات البيانات / الغرض / الأساس النظامي | Recipient / Data classes / Purpose / Legal basis |
| privacy.disclosure.empty | لم تُرسل أي بيانات شخصية لجهة خارجية حتى الآن. | No personal data has been sent outside so far. |

## 6. Sub-processors — `/privacy/subprocessors`
Read-only list maintained by us (SubProcessor): name · service · country · safeguard · since. Changes are
notified to the tenant (banner on the summary: "تحديث على قائمة المعالجين الفرعيين بتاريخ …"). Empty is not expected.
| Key | Arabic | English |
|-----|--------|---------|
| privacy.tab.subprocessors | المعالجون الفرعيون | Sub-processors |
| privacy.sub.intro | الجهات التي نستعين بها لتشغيل الخدمة وتعالج بيانات شركتك نيابةً عنا. | The providers we use to run the service that process your company's data on our behalf. |
| privacy.sub.col.name / service / country / safeguard / since | الجهة / الخدمة / الدولة / ضمانات الحماية / منذ | Provider / Service / Country / Safeguards / Since |
| privacy.sub.changed | تم تحديث قائمة المعالجين الفرعيين بتاريخ {date}. | The sub-processor list was updated on {date}. |

## 7. Security incidents — `/privacy/incidents`
Record (SecurityIncident): detected at · data classes affected · status · notified controller at · notified SDAIA at ·
actions. Clock: **72 hours** to SDAIA from awareness (pdpl-checklist; for tenant data the tenant files, we supply
the facts). The list shows a countdown from detection for open incidents.
Creating an incident: OWNER only, dialog with detected-at (date+time), description, classes; then timeline entries.
| Key | Arabic | English |
|-----|--------|---------|
| privacy.tab.incidents | الحوادث الأمنية | Security incidents |
| privacy.incident.new | تسجيل حادثة | Record an incident |
| privacy.incident.col.detected / classes / status / sdaia | وقت الاكتشاف / البيانات المتأثرة / الحالة / إبلاغ سدايا | Detected / Data affected / Status / SDAIA notified |
| privacy.incident.clock | باقي {hours, plural, zero {أقل من ساعة} one {ساعة واحدة} two {ساعتان} few {# ساعات} many {# ساعة} other {# ساعة}} على مهلة إبلاغ سدايا (72 ساعة من العلم بالحادثة). | {hours, plural, =0 {Less than an hour} one {# hour} other {# hours}} left of the 72-hour SDAIA notification window. |
| privacy.incident.clock_passed | تجاوزت مهلة الـ72 ساعة. سجّل وقت الإبلاغ وسببه. | The 72-hour window has passed. Record when it was reported and why. |
| privacy.incident.mark_notified | تسجيل وقت إبلاغ سدايا | Record SDAIA notification time |
| privacy.incident.empty | لا توجد حوادث أمنية مسجلة. | No security incidents recorded. |

RTL/A11y (all tabs): tablist with arrow-key navigation (left/right arrows **reverse** in RTL: ArrowLeft = next tab);
tables have captions; legal-basis/class values are text badges; long text (reasons, actions) wraps, never truncates
without a "عرض المزيد" button; times in the incident tab show date + time + timezone.

## Assumptions and open questions (this file)
| # | Item | To |
|---|------|----|
| A1 | HR_ADMIN sees the DSR tab (to process requests) but not incidents/holds | claude-security / claude-orch |
| A2 | DSR export format shown to the admin = JSON + PDF (pdpl-checklist §4) — preview screen designed generically | claude-backend |
| A3 | Who can place a legal hold: OWNER only | claude-security |
| A4 | pdpl-checklist is IN REVIEW; clocks (30+30 days, day 20/28 alerts, 72 h) must be re-checked when it is approved | claude-research |
