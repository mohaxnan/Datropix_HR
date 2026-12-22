# 18 — Self check-in / check-out: the employee's punch, the privacy notice, and the HR settings left after W1

> Card T-0242 (slices W2, plus the W1 parts that wait for S2 / S3 / S4, plus backlog u617-1..5) · Status: **v1.0 for
> build** (claude-ux, 2026-12-22) · Conventions, states, terms: [README.md](README.md)
> Sources: the card's §1–§6, §4a, S2–S4 contracts and W1–W3 text (main 96437735); the W1 strings already on main
> (`time.json` `punchPlaces.*`, `schedule.json` `policies.location.*`, `me.json`); my PR #617 review
> (`reports/reviews/2026-12-22_0708_claude-ux_PR617_T-0242-w1.md`). Our own design and wording (CONSTRAINTS rule 20).
> **[D#]** decision taken here (§9), **[A#]** assumption for the builder to confirm with the contract.
> i18next form: `{{name}}` placeholders, Arabic plurals as `_zero/_one/_two/_few/_many/_other` keys (as `me.json`
> `leave.days_*`). The card's §4a writes the same plurals in ICU form; this file is the one to copy into JSON.

## 0. Who uses it, for what job
| Person | Job | Where |
|--------|-----|-------|
| Employee (`time.punch.self`) | Check in or out from the browser in two taps, know at once whether it counted, and what to do if not | §2, §3, §4 |
| Employee, first time | Learn honestly what happens to his location before anything is read | §3 notice |
| HR admin (`time.shift.manage`) | Decide whether positions outside the fence are kept, and for how long; switch self-punch on | §5 |
| HR admin (`time.device.manage`) | Choose whether a phone must be bound, see and release an employee's phone | §6 |

## 1. Owner questions O1–O3 as this brief uses them
The card lists O1–O3 with a recommended answer each; W1 (merged, #617) already follows those answers. This brief uses the
same answers. **If the Owner answers differently, only the sections named in the last column change.**
| # | Answer used | Effect on the copy | Sections that change otherwise |
|---|---|---|---|
| O1 map tiles | (a) no map for now | Places are shown **by name only** to the employee; no map, no coordinates on his screen; no external map link | §2.3, §2.6 |
| O2 web punch | yes, per policy, off by default | The browser punch exists only where the company switched self-punch on **and** the policy ticks «المتصفح» | §2.1 (whole W2) |
| O3 180 days | yes: default **and** maximum 180, company may choose 30–180 | Notice says the company's number of days; settings hint says "less, never more" | §3, §5.2 |

## 2. W2 — the employee's punch (`web/src/modules/me/punch/**`, one card on «صفحتي»)

### 2.1 Where it shows, and when it does not
The punch card sits **first** on «صفحتي» (above «حضور اليوم»), because it is the only time-bound action there. **[D1]**
| `GET /v1/me/punch-status` says | What the employee sees |
|---|---|
| loading | Card skeleton with the title only; the button is not drawn yet (no tap on a half-known state) |
| `enabled = false` | **No card at all.** The company does not use self-punch; telling him so every day is noise. **[D2]** |
| policy `mode = BLOCKED` | Card with title and one line `punch.blocked` — no button |
| `WEB` not in `policy.channels` | Card with one line `punch.webNotAllowed` — no button |
| 403 (no `time.punch.self`) | No card (as `enabled = false`) |
| account not linked to an employee | Existing `home.notLinked` block; no punch card |
| error / network | `punch.loadError` + «حاول مرة ثانية» |
| allowed | The button (§2.2), the policy line, today's punches (§2.4) |

### 2.2 The button and the flow
One large primary button, full width on a phone, min 48 px tall (design-system 44 px + margin for a thumb). Its text
**names the direction** the server proposes (`next_direction`). Under it, a small text button for the other direction
(a forgotten check-out). **[D3]**

```
┌ تسجيل الحضور ─────────────────────────────────┐
│ سياستك: مكتب الرياض · من داخل نطاق أي موقع للشركة   │
│ [        سجّل حضورك        ]                    │
│ نسيت تسجيل انصرافك؟ سجّل انصراف بدلاً من ذلك       │
│ يطلب المتصفح إذن قراءة موقعك مرة واحدة عند الضغط.   │
│ كيف نستخدم موقعك                                 │
│ ── بصمات اليوم ──                                 │
│ 7:58 ص · دخول · داخل نطاق مكتب الرياض · من المتصفح  │
└──────────────────────────────────────────────┘
```
Flow after the tap (one tap = one fresh `Idempotency-Key`; the button is disabled with `aria-busy` until the answer):
1. Notice not acknowledged → the notice dialog (§3). No position read before «اطلعت».
2. `navigator.geolocation.getCurrentPosition` (card W2: once, `maximumAge: 0`, 15 s). Button text: `punch.locating`.
3. `POST /v1/me/punches` with `channel: "WEB"`. Button text: `punch.sending`.
4. The result (§2.3) is written in a `role="status"` region under the button; a refusal in `role="alert"`. Focus stays
   on the button; the region is announced. **[D4]**

### 2.3 Copy — the card and the result (namespace `me`, keys under `punch.*`)
| Key | Arabic | English |
|---|---|---|
| punch.title | تسجيل الحضور | Check in / out |
| punch.policyLine | سياستك: {{policy}} · {{mode}} | Your rule: {{policy}} · {{mode}} |
| punch.modeShort.SCHEDULE | من مكان دوامك اليوم | from today's place of work |
| punch.modeShort.ANY_COMPANY_LOCATION | من داخل نطاق أي موقع للشركة | from inside any company location |
| punch.modeShort.LOCATION_GROUP | من مواقع محددة لك | from the places set for you |
| punch.modeShort.ANYWHERE | من أي مكان | from anywhere |
| punch.in | سجّل حضورك | Check in |
| punch.out | سجّل انصرافك | Check out |
| punch.otherIn | نسيت تسجيل حضورك؟ سجّل حضور بدلاً من ذلك | Forgot to check in? Check in instead |
| punch.otherOut | نسيت تسجيل انصرافك؟ سجّل انصراف بدلاً من ذلك | Forgot to check out? Check out instead |
| punch.permissionHint | يطلب المتصفح إذن قراءة موقعك مرة واحدة عند الضغط. | Your browser will ask to read your location once, when you tap. |
| punch.howWeUse | كيف نستخدم موقعك | How we use your location |
| punch.places | الأماكن المسموحة لك: {{list}} | Places allowed for you: {{list}} |
| punch.locating | جارٍ تحديد موقعك… | Finding your location… |
| punch.sending | جارٍ التسجيل… | Recording… |
| punch.done.IN | تم تسجيل حضورك الساعة {{time}}. | Checked in at {{time}}. |
| punch.done.OUT | تم تسجيل انصرافك الساعة {{time}}. | Checked out at {{time}}. |
| punch.verdict.INSIDE | داخل نطاق {{place}} | Inside {{place}} |
| punch.verdict.OUTSIDE | خارج النطاق | Outside the fence |
| punch.verdict.OUTSIDE_NEAR | خارج النطاق · {{distance}} من {{place}} | Outside the fence · {{distance}} from {{place}} |
| punch.verdict.NOT_CHECKED | بدون موقع | No location |
| punch.outsideNote | سُجّلت بصمتك، وتظهر للموارد البشرية أنها خارج النطاق. | Your punch counts; HR sees it as outside the fence. |
| punch.flag.LOW_ACCURACY | دقة الموقع ضعيفة | Low location accuracy |
| punch.flag.MOCKED_POSITION | الجهاز أبلغ أن الموقع غير حقيقي | The device reported a simulated location |
| punch.source.SELF_WEB | من المتصفح | from the browser |
| punch.source.SELF_MOBILE | من الجوال | from the phone |
| punch.source.MANUAL | أدخلتها الموارد البشرية | entered by HR |
| punch.source.IMPORT | من ملف جهاز البصمة | from the punch-machine file |
| punch.direction.IN | دخول | In |
| punch.direction.OUT | خروج | Out |
| punch.today | بصمات اليوم | Today's punches |
| punch.todayNone | لم تُسجَّل لك بصمة اليوم بعد. | No punches today yet. |
| punch.blocked | التسجيل بنفسك غير متاح لك. تسجّل الموارد البشرية حضورك بالطرق الأخرى. | Self check-in is not available to you. HR records your attendance in the other ways. |
| punch.webNotAllowed | سياستك تسمح بالتسجيل من تطبيق الجوال فقط، لا من المتصفح. | Your rule allows check-in from the phone app only, not from the browser. |
| punch.loadError | تعذّر تحميل حالة التسجيل. | Couldn't load your check-in status. |
| punch.retry | حاول مرة ثانية | Try again |
| punch.correction | اطلب تصحيح بصمة | Request a punch correction |
| unit.metres_zero/one/two/few/many/other | {{n}} متر / متر واحد / متران / {{n}} أمتار / {{n}} متراً / {{n}} متر | 0 m / 1 m / 2 m / {{n}} m … (English: `{{n}} m`) |
| unit.km | {{n}} كم | {{n}} km |

- Distance: under 1000 m in metres (plural keys); from 1000 m in km with one decimal («2.4 كم»). Western digits.
- Time: 12 h with ص / م (README Q5), the company's time zone, wrapped in `<bdi>`.
- Chips are **text**, never colour alone: green tone + «داخل نطاق …», amber tone + «خارج النطاق». No word "verified" /
  «موثّق» / «تم التحقق» anywhere (card F4). **[D5]**
- `punch.places` lists names only, collapsed under `<details>` when more than three (O1: no map, no coordinates).

### 2.4 Today's punches
One line per punch, newest last: `{{time}} · {{direction}} · {{verdict}} · {{source}}`; flags as extra chips. Punches from
HR / import show `punch.verdict.NOT_CHECKED` only if the server sends `NOT_CHECKED` — **[A1]** the builder may hide the
verdict chip for `MANUAL` / `IMPORT` instead (cleaner; same meaning). List is `<ul aria-label="بصمات اليوم">`.

### 2.5 Refusals — every code is a sentence with the way out (`punch.refused.*`)
| Code | Arabic | English | Action shown |
|---|---|---|---|
| OUTSIDE_FENCE | أنت خارج نطاق الأماكن المسموحة لك. أقرب مكان: {{place}} على بُعد {{distance}}. | You are outside the places allowed for you. Nearest: {{place}}, {{distance}} away. | «اطلب تصحيح بصمة» (T-0237 flow) + «حاول مرة ثانية» |
| OUTSIDE_FENCE (no `nearest`) | أنت خارج نطاق الأماكن المسموحة لك. | You are outside the places allowed for you. | same |
| NO_PLACE_TODAY | ما لك مكان دوام اليوم: لا وردية بمكان ولا موقع عمل في ملفك. تواصل مع الموارد البشرية. | You have no place of work today: no shift with a place and no work location on your file. Contact HR. | «اطلب تصحيح بصمة» |
| NO_FENCED_LOCATION | ما حدّدت الشركة نطاقاً لأي موقع بعد، فما يُقبل التسجيل. تواصل مع الموارد البشرية. | The company has not set a fence on any location yet, so check-in is refused. Contact HR. | «اطلب تصحيح بصمة» |
| SELF_PUNCH_BLOCKED | = punch.blocked | = punch.blocked | — (card redraws without the button) |
| SELF_PUNCH_OFF | التسجيل بنفسك متوقف في الشركة الآن. | Self check-in is switched off in your company now. | — (card disappears on reload) |
| CHANNEL_NOT_ALLOWED | = punch.webNotAllowed | = punch.webNotAllowed | — |
| PRIVACY_NOTICE_REQUIRED | لازم تطّلع على إشعار الخصوصية قبل التسجيل. | You need to read the privacy notice before checking in. | reopens the notice (§3) |
| POSITION_REQUIRED | ما وصلنا موقعك. الموقع شرط لتسجيل الحضور بنفسك. | We didn't get your location. Your location is required to check in yourself. | «حاول مرة ثانية» |
| INVALID_POSITION | وصل موقع غير صالح من المتصفح. حاول مرة ثانية. | The browser sent an invalid location. Try again. | «حاول مرة ثانية» |
| LOW_ACCURACY | دقة موقعك ضعيفة الآن. اقترب من نافذة أو مكان مفتوح، وشغّل الـ Wi-Fi إن أمكن، ثم حاول مرة ثانية. | Your location is not precise enough. Move near a window or outdoors, turn on Wi-Fi if you can, then try again. | «حاول مرة ثانية» |
| STALE_POSITION | قراءة الموقع قديمة أو وقت جهازك غير مضبوط. تأكد من ضبط الوقت تلقائياً ثم حاول مرة ثانية. | The location reading is old or your device clock is off. Set the time to automatic, then try again. | «حاول مرة ثانية» |
| MOCKED_POSITION | جهازك أبلغ أن الموقع غير حقيقي (برنامج تغيير موقع). أوقفه ثم حاول مرة ثانية. | Your device reported a simulated location (a location-changing app). Turn it off and try again. | «حاول مرة ثانية» |
| DEVICE_NOT_BOUND | هذا الجوال غير مربوط بحسابك. اطلب ربطه من التطبيق. | This phone is not linked to your account. Ask to link it from the app. | (phone only, M1) |
| DEVICE_BOUND_TO_OTHER | هذا الجوال مربوط بحساب آخر في الشركة. سجّل من جوالك أنت. | This phone is linked to another account in the company. Use your own phone. | (phone only, M1; never a name) |
| IDEMPOTENCY_KEY_REUSED | حصل تعارض في الإرسال. حاول مرة ثانية. | Something clashed while sending. Try again. | «حاول مرة ثانية» (new key) |
| 429 | حاولت كثيراً خلال دقيقة. انتظر دقيقة ثم حاول. | Too many tries in a minute. Wait a minute and try again. | button re-enabled after 60 s |
| 5xx / network | ما اكتمل التسجيل بسبب انقطاع. حاول مرة ثانية — لن تُسجَّل البصمة مرتين. | Check-in didn't finish because of a connection problem. Try again — it won't be recorded twice. | «حاول مرة ثانية» (same key: automatic retry of the same tap) |
| unknown code | تعذّر التسجيل الآن. حاول مرة ثانية، وإذا تكرر تواصل مع الموارد البشرية. | Couldn't check in now. Try again; if it keeps happening, contact HR. | «حاول مرة ثانية» |

The employee is **never stuck** (card W2): every refusal that is about place or rule offers «اطلب تصحيح بصمة».

### 2.6 Browser location permission (`punch.geo.*`) — the browser draws its own prompt; we only explain
No custom "allow?" dialog of ours before the browser's (one prompt, not two). The line `punch.permissionHint` sits under
the button **before** the tap, so the browser prompt is expected. **[D6]**
| Browser answer | Arabic | English |
|---|---|---|
| PERMISSION_DENIED (1) | المتصفح ما سمح بقراءة موقعك، فما أُرسل شيء. للسماح: اضغط رمز القفل بجانب عنوان الصفحة ← «الموقع» ← «السماح»، ثم «حاول مرة ثانية». على الآيفون: الإعدادات ← الخصوصية ← خدمات الموقع ← Safari ← «أثناء الاستخدام». | Your browser did not allow your location, so nothing was sent. To allow it: click the lock next to the address ← "Location" ← "Allow", then "Try again". On iPhone: Settings ← Privacy ← Location Services ← Safari ← "While Using". |
| POSITION_UNAVAILABLE (2) | ما قدر جهازك يحدّد موقعك الآن. تأكد أن خدمات الموقع شغّالة في الجهاز، ثم حاول مرة ثانية. | Your device couldn't find your location now. Check that location services are on, then try again. |
| TIMEOUT (3) | تأخر تحديد موقعك أكثر من 15 ثانية. انتقل لمكان أوضح وحاول مرة ثانية. | Finding your location took more than 15 seconds. Move somewhere clearer and try again. |
| no `navigator.geolocation` / not a secure context | متصفحك ما يدعم قراءة الموقع. استعمل متصفحاً حديثاً (Chrome أو Safari أو Edge). | Your browser can't read location. Use a recent browser (Chrome, Safari or Edge). |
On every browser failure: **no request is sent** (card W2 acceptance), and the text says so in the denied case.

## 3. The privacy notice dialog (`punch.notice.*`) — notice, not consent
Built from `punch-status.notice` only; nothing hard-coded (card §4a, S2). Order of the lines = the order below.
| Key | Arabic | English |
|---|---|---|
| punch.notice.title | قبل أول تسجيل حضور: كيف نستخدم موقعك | Before your first check-in: how we use your location |
| punch.notice.controller | الجهة المسؤولة عن بياناتك: {{company}} | Responsible for your data: {{company}} |
| punch.notice.what | نقرأ موقعك مرة واحدة فقط لحظة ضغطك على «سجّل حضورك» أو «سجّل انصرافك». ما نتابع موقعك في الخلفية أبداً. | We read your location once, only when you tap "Check in" or "Check out". We never track it in the background. |
| punch.notice.why | الغرض: التحقق من حضورك في مكان العمل تنفيذاً لعقد العمل. وإذا كان التسجيل خارج نطاق مواقع العمل نحتفظ بالإحداثيات للتحقق منه ومنع التلاعب (مصلحة مشروعة لصاحب العمل). | Purpose: checking your attendance at the place of work under your employment contract. If a punch is outside the work locations, we keep its coordinates to check it and prevent misuse (the employer's legitimate interest). |
| punch.notice.kept_one / _two / _few / _many / _other | داخل نطاق الموقع: نحفظ اسم الموقع فقط بدون إحداثيات. خارج النطاق: نحفظ الإحداثيات (بدقة تقارب 11 متراً) لمدة {يوم واحد / يومين / {{n}} أيام / {{n}} يوماً / {{n}} يوم} ثم تُحذف، إلا إذا ارتبطت بقضية أو تظلّم مفتوح. | Inside a location: we keep only the location name, no coordinates. Outside: we keep the coordinates (to about 11 m) for {1 day / {{n}} days}, then delete them, unless they are tied to an open case or grievance. |
| punch.notice.kept_none (when `keeps_outside_position = false`) | داخل نطاق الموقع: نحفظ اسم الموقع فقط. خارج النطاق: نحفظ أنه خارج النطاق والمسافة لأقرب موقع فقط. ما نحفظ إحداثيات أبداً. | Inside a location: we keep only its name. Outside: we keep only that it was outside and the distance to the nearest location. We never keep coordinates. |
| punch.notice.who | يطّلع عليها موظفو الموارد البشرية المخوّلون في {{company}} فقط، وتُحفظ داخل المملكة، ومحميّة بصلاحية خاصة وسجل لكل اطّلاع. | Only authorised HR staff of {{company}} can see them; they are stored in Saudi Arabia, protected by a dedicated permission and a log of every view. |
| punch.notice.required | الموقع شرط لتسجيل الحضور بنفسك. إذا ما سمحت بقراءته ما تقدر تسجّل من هنا، وتسجّل الموارد البشرية حضورك بالطرق الأخرى. | Your location is required to check in yourself. If you don't allow it you can't punch here, and HR records your attendance in the other ways. |
| punch.notice.rights | لك حق الاطلاع على بياناتك ونسخة منها وتصحيحها وطلب إتلافها. للتواصل: {{contact}} | You may see your data, get a copy, correct it and ask for its destruction. Contact: {{contact}} |
| punch.notice.dpo (only when `dpo_contact` is set; own line) | مسؤول حماية البيانات: {{dpo}} | Data protection officer: {{dpo}} |
| punch.notice.ack | اطلعت | I have read this |
| punch.notice.later | ليس الآن | Not now |
| punch.notice.laterLine | لازم تطّلع على إشعار الخصوصية قبل أول تسجيل. | You need to read the privacy notice before your first check-in. |
| punch.notice.updated (title when a new version follows an old ack) | تحدّث إشعار استخدام موقعك | The notice about your location was updated |
| punch.notice.versionChanged (409) | تغيّر نص الإشعار قبل لحظات. اقرأه من جديد. | The notice changed a moment ago. Please read it again. |
| punch.notice.ackError | ما حُفظ اطلاعك بسبب انقطاع. حاول مرة ثانية. | Your acknowledgement wasn't saved because of a connection problem. Try again. |
| punch.notice.close (read-only reopen) | إغلاق | Close |

Behaviour:
- Modal dialog, `aria-labelledby` = title, `aria-describedby` = the `what` line; body scrolls, buttons stay visible.
  Esc and the close × = «ليس الآن». Focus starts on the title (not on «اطلعت»: nobody "reads" by Enter-bouncing). **[D7]**
- «اطلعت» → `POST …/acknowledgements {version, channel: "WEB"}` → dialog closes → the punch flow continues **from step 2
  of the same tap** (he does not tap twice). 409 → `versionChanged`, the text reloads, the button stays.
- «ليس الآن» → no punch, no geolocation call, `laterLine` under the button.
- Reopen any time from «كيف نستخدم موقعك»: same lines, only «إغلاق» (no second ack, no withdraw).
- Words that must not appear: «أوافق», «موافقة», «سحب الموافقة», «موثّق». It is a notice (card §4, PDPL C-1).
- Change vs card §4a: the company name gets its own first line (`controller`, IR 4(1)(a) asks for the controller's
  identity first) and the DPO is its own line instead of `{dpo_line}` glued to the contact — easier to translate and to
  hide. Numbers in Western digits (design-system), so «11» not «١١». Same meaning; nothing removed. **[D8]**

## 4. Accessibility checks for W2 (WCAG 2.2 AA)
Button ≥ 44 × 44 px, text names the direction (2.5.3 label-in-name); busy state announced (`aria-busy` + the button
text changes); results in a live region (4.1.3); chips have text (1.4.1); dialog focus trap and return to the button
(2.4.3); the distance and time inside `<bdi>`; reflow at 320 px — the button full width, today's list wraps.

## 5. W1 parts that wait for S2 / S4 (HR settings, `time.json` `punchPlaces.*` and `schedule.json` `policies.location.*`)

### 5.1 "Keep coordinates outside the fence" (S2, in the policy dialog; `schedule.json policies.location.*`)
| Key | Arabic | English |
|---|---|---|
| keepOutside | الاحتفاظ بإحداثيات التسجيل خارج النطاق | Keep the coordinates of punches outside the fence |
| keepOutsideHint | لمراجعة التسجيل الاستثنائي ومنع التلاعب. يُحفظ داخل النطاق اسم الموقع فقط في كل الأحوال. إذا ألغيته نحفظ أنه خارج النطاق والمسافة فقط، بدون إحداثيات. | To review exceptional punches and prevent misuse. Inside the fence only the location name is ever kept. If you untick it we keep only that it was outside and the distance, no coordinates. |
| keepOutsideAnywhere (shown under it when mode = ANYWHERE and fewer than 2 fenced locations) | مع «من أي مكان» وقلّة المواقع ذات النطاق سيكون أغلب التسجيل خارج النطاق، فتتجمّع إحداثيات الموظفين مرتين يومياً. ألغِ الخيار إذا لن تراجعها. | With "from anywhere" and few fenced locations most punches will be outside, so employees' coordinates pile up twice a day. Untick it if nobody will review them. |
| keepOutsideNotice | تغييره يعرض إشعار الخصوصية على موظفي هذه السياسة من جديد. | Changing it shows the privacy notice again to this policy's employees. **[A2]** |
- On by default. Hidden for `BLOCKED` (nothing is read). Checkbox, not a switch: it is saved with the dialog.
- **[A2]** `keepOutsideNotice` only if S2 bumps the notice version when the policy flag changes (the notice text differs:
  `kept` vs `kept_none`). If S2 does not, drop the line and raise it with claude-backend (the employee would read a
  notice that promises coordinates that are no longer kept — harmless — or the reverse — not harmless).

### 5.2 Company settings (S2 + S4; settings list keys, namespace the settings list uses today)
| Setting | Label (ar) | Hint (ar) | Label / hint (en) |
|---|---|---|---|
| `time.self_punch.enabled` | تسجيل الموظف حضوره بنفسه | عند الإيقاف يُرفض كل تسجيل ذاتي، وتبقى الطرق الأخرى كما هي. التشغيل وحده لا يكفي: سياسة الموظف تحدّد هل يسجّل ومن أين. | Employees check in themselves · Off refuses every self check-in; other ways are unchanged. Turning it on is not enough: the employee's rule decides whether and from where. |
| `time.self_punch.max_accuracy_m` | أقصى خطأ مقبول في الموقع (متر) | من 20 إلى 500 متر. إذا كانت دقة الجوال أسوأ يُرفض التسجيل في السياسات التي تشترط النطاق، ويُعلَّم «دقة ضعيفة» في «من أي مكان». القيمة الشائعة 100. | Largest accepted location error (m) · 20–500 m. Worse accuracy is refused where a fence is required and flagged "low accuracy" under "from anywhere". Common value 100. |
| `time.punch.position.retention_days` | مدة حفظ إحداثيات التسجيل خارج النطاق (يوم) | تقدر تقلّلها، ما تقدر تزيد عن 180 يوماً. تُحذف بعدها تلقائياً إلا ما ارتبط بقضية أو تظلّم مفتوح. تغييرها يعرض إشعار الخصوصية على الموظفين من جديد. | How long coordinates outside the fence are kept (days) · You can lower it, not raise it above 180. They are deleted automatically, except those tied to an open case or grievance. Changing it shows the privacy notice to employees again. |
| `privacy.contact` | جهة التواصل للخصوصية | تظهر للموظفين في إشعار الخصوصية لطلبات الاطلاع والتصحيح والإتلاف. بريد أو رقم داخلي للموارد البشرية، لا بريد شخص. تغييرها يعرض الإشعار من جديد. | Privacy contact · Shown to employees in the privacy notice for access, correction and destruction requests. An HR mailbox or extension, not a person's mail. Changing it shows the notice again. |
| `privacy.dpo_contact` | مسؤول حماية البيانات (اختياري) | إذا عيّنت الشركة مسؤولاً يظهر في الإشعار، وإلا يُخفى السطر. | Data protection officer (optional) · Shown in the notice if set; otherwise the line is hidden. |
Field errors: `retention_days` 29 → «أقل قيمة 30 يوماً.» · 181 → «أكثر قيمة 180 يوماً.» (en "Lowest is 30 days." /
"Highest is 180 days."); `max_accuracy_m` → «من 20 إلى 500 متر.»; `privacy.contact` empty while self-punch is on →
warning (not error) «بدون جهة تواصل يظهر في الإشعار: تواصل مع الموارد البشرية.» **[A3]** if S4 makes it required instead.

## 6. W1 / W3 — device binding (S3)

### 6.1 Tab «ربط الجوال» on the punch-places page (`time.json` `punchPlaces.devices.*`; right `time.device.manage`)
Three radio cards (same pattern as the five modes: fieldset + legend, title + one effect sentence).
| Key | Arabic | English |
|---|---|---|
| devices.tab | ربط الجوال | Phone binding |
| devices.legend | ربط تسجيل الموظف بجواله | Tie an employee's punches to his phone |
| devices.mode.OFF.title | بدون ربط | No binding |
| devices.mode.OFF.effect | يسجّل الموظف من أي جوال يدخل منه بحسابه. | The employee can punch from any phone he signs in on. |
| devices.mode.BLOCK_PUNCH.title | منع التسجيل من جوال غير مربوط | Block punches from an unlinked phone |
| devices.mode.BLOCK_PUNCH.effect | أول جوال يستعمله الموظف بعد التشغيل يُربط به تلقائياً. من جوال آخر يقدر يطّلع ويقدّم طلبات، لكن ما يقدر يسجّل حضوره حتى يُعتمد ربط الجوال الجديد. | The first phone he uses after this is turned on is linked automatically. From another phone he can read and send requests but cannot punch until the new phone is approved. |
| devices.mode.BLOCK_APP.title | منع التطبيق كله على جوال غير مربوط | Block the whole app on an unlinked phone |
| devices.mode.BLOCK_APP.effect | مثل السابق، لكن الجوال غير المربوط ما يفتح فيه إلا طلب ربط الجوال. | As above, but an unlinked phone opens only the phone-link request. |
| devices.webNote | الربط للجوال فقط: المتصفح لا يُربط بجهاز، ويحكمه اختيار «المتصفح» في سياسة المكان. | Binding is for phones only: a browser can't be tied to a device; it is governed by the "Browser" box in the place rule. |
| devices.appNote | يعمل بعد إطلاق تطبيق الجوال. | Works once the phone app is released. |
| devices.limit | الربط يمنع إعارة الجوال لزميل، ولا يمنع شخصاً يتلاعب بجواله عن قصد. | Binding stops lending a phone to a colleague; it does not stop someone tampering with his own phone on purpose. |
| devices.chain | من يعتمد ربط جوال جديد؟ تحدّده سلسلة الموافقات لطلب «ربط جوال جديد». | Who approves a new phone? The approval chain of the "Link a new phone" request decides. |
| devices.chainLink | افتح سلسلة الموافقات | Open the approval chain |
| devices.chainAuto (S3-10: chain auto-approves) | تنبيه: سلسلة هذا الطلب تعتمد تلقائياً، فأي جوال جديد يُربط بلا مراجعة. | Warning: this request's chain approves automatically, so any new phone is linked without review. |
| devices.requestType (request-type name) | ربط جوال جديد | Link a new phone |
| devices.saved | حُفظ وضع ربط الجوال. | Phone binding mode saved. |
Without `time.device.manage`: the tab shows the current mode read-only with «تغييره يحتاج صلاحية إدارة أجهزة الحضور.»

### 6.2 Employee file → «الحضور» tab: his phones (W3; `people.json` or `time.json punchPlaces.employee.devices.*`)
| Key | Arabic | English |
|---|---|---|
| devices.title | جوال التسجيل | Punch phone |
| devices.none | ما رُبط له جوال بعد. يُربط أول جوال يستعمله في التطبيق. | No phone linked yet. The first phone he uses in the app will be linked. |
| devices.row | {{label}} · {{platform}} · مربوط منذ {{date}} · آخر استخدام {{lastSeen}} | {{label}} · {{platform}} · linked since {{date}} · last used {{lastSeen}} |
| devices.status.ACTIVE / REPLACED / RELEASED | مربوط / استُبدل بجوال آخر / فُكّ ربطه | Linked / Replaced / Released |
| devices.release | فك الربط | Release |
| devices.releaseTitle | فك ربط {{label}}؟ | Release {{label}}? |
| devices.releaseBody | بعد فك الربط يُربط تلقائياً أول جوال يستعمله الموظف في التطبيق. استعمله إذا ضاع جواله أو تغيّر وما يقدر يقدّم طلب ربط. | After release, the first phone he uses in the app is linked automatically. Use it when his phone is lost or changed and he can't send a link request. |
| devices.reason | السبب (مطلوب) | Reason (required) |
| devices.reasonError | اكتب سبب فك الربط. | Write the reason for the release. |
| devices.released | فُكّ ربط الجوال. | The phone was released. |
| devices.pending | عنده طلب ربط جوال جديد بانتظار الموافقة. | He has a new-phone request waiting for approval. **[A4]** if the list exposes it |
Platform: `IOS` → «آيفون», `ANDROID` → «أندرويد». Dates: date only (Hijri · Gregorian per preference); `last_seen_on` is a
date by design — never show a time. Out of scope → 404 → «غير متاح» (existing `employee.notFound*`).

### 6.3 Phone app screens (M1, Phase 5) — for the record only
Binding-request screen states: «هذا الجوال غير مربوط بحسابك» + «اطلب ربط هذا الجوال» → waiting «طلبك بانتظار الموافقة» /
approved «رُبط هذا الجوال بحسابك» / rejected «ما تمت الموافقة على ربط هذا الجوال. تواصل مع الموارد البشرية.» / withdraw
«اسحب الطلب». The punch and notice copy of §2–§3 is reused as is. Written fully when M1 starts.

## 7. Backlog u617-1..5 (W1 follow-ups; land with W2 or the next W1 touch)
| # | Change | Key / copy (ar · en) |
|---|---|---|
| u617-1 | Repeat the home-fence warning **inside** the fence dialog, above the coordinate fields, tone warning, short form | `fence.homeWarningShort`: لا تضع نطاقاً على منزل موظف: إحداثيات المنزل بيانات شخصية. لمن يعمل من منزله استعمل «من أي مكان». · Don't put a fence on an employee's home: home coordinates are personal data. For someone working from home use "from anywhere". |
| u617-2 | EN mode title "Not allowed" → **"Self check-in blocked"** (update the test that asserts it) | `modes.BLOCKED.title` (en) + `schedule.json policies.location.modes.BLOCKED.title` (en) |
| u617-3 | Group dialog: tie each list's error to its fieldset: `aria-describedby` on the fieldset + `role="alert"` on the `<p>` (WCAG 3.3.1 / 1.3.1). No copy change | — |
| u617-4 | A non-BLOCKED policy whose only channel is the phone: one line in the policy list summary and on the employee tab | `policies.location.phoneOnlyNow` / `employee.phoneOnlyNow`: لا أحد يسجّل بهذه السياسة حتى إطلاق تطبيق الجوال. أضف «المتصفح» إذا تبغى التسجيل الآن. · Nobody can punch under this rule until the phone app is released. Add "Browser" if you want check-in now. (Drop the line when app sessions exist: T-0245 + M1.) |
| u617-5 | «خصّص له سياسة»: under the picker, show the chosen policy's mode effect (reuse `policies.location.modes.<MODE>.effect`) and its channels, before «احفظ» | `employee.preview`: بعد الحفظ: {{effect}} · Channels: {{channels}} / بعد الحفظ: … · After saving: {{effect}} · Channels: {{channels}} |

## 8. Terms (add to README glossary)
| Term | Arabic | Note |
|---|---|---|
| check in / check out (action) | سجّل حضورك / سجّل انصرافك | button verbs; the record is «بصمة» (as `me.json attendance`) |
| fence | نطاق | never «سياج» in UI copy (W1 search keywords may keep it) |
| outside the fence | خارج النطاق | |
| place rule / location policy | سياسة المكان | as W1 |
| phone binding | ربط الجوال | not «توثيق الجهاز» |
| notice acknowledgement | اطلعت | never «أوافق» |

## 9. Decisions taken here (claude-orch may overrule)
- **D1** Punch card first on «صفحتي». **D2** No card when the company has self-punch off (no daily "not available" noise);
  a card with a sentence when his rule blocks him or excludes the browser (he may wonder why colleagues can).
- **D3** The other direction is a small text button, not a second big button (one obvious action, still not stuck).
- **D4** Focus stays on the button; result via live region (fast repeat use, screen readers still hear it).
- **D5** Verdict chips are text + tone; never "verified".
- **D6** No pre-prompt dialog of ours; one line under the button explains the browser prompt.
- **D7** Notice dialog focus starts on the title; Esc = «ليس الآن»; «اطلعت» continues the same tap.
- **D8** §4a refined: company line first, DPO on its own line, Western digits; meaning unchanged.
Assumptions to confirm with the contract: **A1** verdict chip for MANUAL / IMPORT; **A2** notice version bump when
`keep_outside_position` changes; **A3** `privacy.contact` optional vs required; **A4** pending binding request visible in
the HR devices list.

## 10. Review checks (claude-ux on W2 and the W1 follow-ups)
- Every key above exists in ar and en (i18n parity test); every refusal code of S2 maps to a sentence; unknown code → fallback.
- No «أوافق» / «موافقة» / «موثّق» / "verified" / "consent" in `me.json punch.*`, `time.json punchPlaces.*`, `schedule.json policies.location.*`.
- Notice lines come from `punch-status.notice` (test with and without DPO, with `keeps_outside_position` false, retention 30 and 180).
- No geolocation call before the tap or before «اطلعت»; browser failures send nothing (card W2 Playwright checks).
- RTL: logical classes only; distances and times in `<bdi>`; button text names the direction.
