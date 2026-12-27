# 19 — The new hire's own file, step by step (`/prehire`, phone first)

> Card T-0264 slice S3 (the new hire's part; HR's invite dialog, progress and review screens are already on main) ·
> Status: **v1.1 for build** (claude-ux, 2026-12-27; v1.1 = copy fixes u800-1..5 from the PR #800 review) · Conventions, states, terms: [README.md](README.md)
> Sources: main 6afd7b49 — `web/src/modules/prehire/PrehireSpacePage.tsx`, `SpaceParts.tsx`, `prehireModel.ts`,
> `prehireApi.ts`; contract `PrehireOwn` / `PrehireSpace` / `PrehireReturned`; server `backend/crates/people/src/prehire/own.rs`
> (`save` replaces his entries and adds 1 to `version`; `submit` checks required fields and papers; uploads do not change
> `version`). Strings already on main: `people.json` → `prehire.space.*`, `prehire.section.*`, `prehire.sectionHint.*`.
> Our own design and wording (CONSTRAINTS rule 20). The reference product was read for comparison only; nothing is copied.
> **[D#]** = decision taken here (§10), **[A#]** = assumption for the builder to confirm (§10).

## 0. The job, and the limits of this slice
| Who | Job |
|-----|-----|
| New hire, on his phone, often for the first time in this product | Fill what the company asked, a little at a time; always know how far he is and what is still missing; send once, sure it is complete; understand at once why HR sent it back |

Limits (from the brief): **one web PR**, **no new dependency**, **no server change**, the page **stays a lazy chunk**
(`PrehireSpacePage` is already `lazy()` in `App.tsx`; the new code is imported only from it — §9).
Unchanged: privacy notice screen, conflict messages, the sent / hired / gone screens, the field controls of `SpaceParts.tsx`,
the confirm dialog before sending.

## 1. The flow
```
privacy notice (as today) ─► start screen ─► step 1 … step N ─► review and send ─► confirm ─► "your file was sent" (as today)
                                  ▲              ▲   ▲ │              │  ▲
                                  │              └───┘ └── Previous ──┘  │ "Edit" on a block opens that step
             returned by HR ──────┘ (the start screen shows the reason, then opens the review)
```
- The start screen is not counted as a step. The review is the last step and is counted.
- Every step can be opened at any time, in any order (§4). Nothing blocks moving on: required fields are checked
  **only at sending** (save and continue later must keep working with half a file). **[D1]**

## 2. How the sections HR picked become steps
Input: `space.sections` (form order) and `space.fields`. Build the list in this order:

| Step id (`?step=`) | Made from | Title key | Hint key |
|---|---|---|---|
| `names` | PERSONAL fields in `NAME_CODES` | `steps.title.names` (new) | `steps.hint.names` (new) |
| `identity` | the other PERSONAL fields (nationality, gender, birth date, ID / iqama / passport numbers, mobile, personal e-mail) | `steps.title.identity` (new) | `steps.hint.identity` (new) |
| `personal` | all PERSONAL fields, **only when one of the two groups above is empty** | `section.PERSONAL` | `sectionHint.PERSONAL` |
| `address` | ADDRESS | `section.ADDRESS` | `sectionHint.ADDRESS` |
| `bank` | BANK | `section.BANK` | `sectionHint.BANK` |
| `emergency` | EMERGENCY_CONTACTS | `section.EMERGENCY_CONTACTS` | `sectionHint.EMERGENCY_CONTACTS` |
| `family` | DEPENDANTS | `section.DEPENDANTS` | `sectionHint.DEPENDANTS` |
| `education` | EDUCATION | `section.EDUCATION` | `sectionHint.EDUCATION` |
| `papers` | PAPERS (only when `space.papers` is not empty) | `section.PAPERS` | `sectionHint.PAPERS` |
| `review` | always last | `steps.title.review` (new) | `steps.hint.review` (new) |

Rules:
1. A section HR picked but with no field on his form is skipped (same rule as today's `fieldsOf(...).length === 0`).
2. PERSONAL can hold 16 fields: too long for one phone screen. It splits into `names` + `identity` when both groups have
   at least one asked field; otherwise it is one step `personal`. **[D2]**
3. Fields keep the form order inside a step, with the controls that exist today (`ValueFields`, `AddressFields`,
   `ListPart`, `PapersPart`). No field is moved between steps by the company; this keeps "a field added to the form
   appears with no extra code" true (card, Addition 2026-12-26): a new PERSONAL code lands in `identity` by default.
4. The list is a pure function in a new `stepsModel.ts` (`stepsOf(space)`), unit-tested.

## 3. When each step saves
The page keeps **one** set of values for the whole form, as today; moving between steps never loses typed text.

| Action | Saves? | What happens |
|---|---|---|
| **«حفظ ومتابعة»** (primary, every data step) | Yes, if anything changed since the last save; no call otherwise | 1. Check the format of the **whole** form (`validateSpace`). 2. A problem in this step → stay, summary at the top, focus on it. 3. A problem only in another step → stay, nothing saved, `steps.problemElsewhere` with a link to that step (§6). 4. Save (`PUT /v1/prehire/me/submission`, the whole form, as today). 5. Open the next step. Required fields are **not** checked here. |
| **«حفظ والعودة إلى المراجعة»** (primary instead of the above, when the step was opened from the review's «تعديل») | Same | Same checks and save, then back to the review. **[D3]** |
| **«حفظ والإكمال لاحقًا»** (secondary, every data step) | Same as above, stays on the step | Status line `steps.savedLater` (says how to come back). |
| **«السابق»**, a step in the step list, the phone's / browser's Back | No | Opens that step; entries stay in memory; the status line keeps saying `space.dirty`; closing the tab still asks (the `beforeunload` guard of today stays). **[D4]** |
| Enter key inside a field | Same as «حفظ والإكمال لاحقًا» (form submit = save, stay) | No jump to another step from a phone's "Go" key. **[D5]** |
| Upload in `papers` | The file goes up at once (today's `Attachments`, camera capture included) | No save call needed. The step's state is read again (§5). |
| **«إرسال ملفي للموارد البشرية»** (review) | Saves first if anything is unsaved (as today's `send()`) | Then the confirm dialog of today, then `POST /v1/prehire/me/submit`. |

Each save that changes a field is one audit row on the server (`SUBMISSION_SAVE`, field names only); a save with no change
is never sent, so walking through the steps adds no rows.

## 4. Where he is, and going back to a step
### 4.1 The step address
- The open step is in the address: `/prehire?step=<id>` (§2). Every move pushes a history entry (`navigate`), so the
  phone's Back goes to the step seen before. `isSpacePath` reads the path only, so the pre-hire routing is unchanged.
- No `?step`, or an id not in this form's list → **replace** (not push) with the right one:
  - nothing saved yet (`own.data` has no value and no paper has a file), or the file was sent back (`own.returned`) → the start screen (`?step` absent, nothing replaced);
  - otherwise → the first step whose state is `MISSING` or `EMPTY` (§5), else `review` ("continue where you stopped"). **[D6]**

### 4.2 Progress line (top of every step, under the page title)
```
الخطوة 3 من 7                                   ← text, always visible
████████████░░░░░░░░░░░░░░░░                    ← bar: decorative, aria-hidden (the text says it)
▸ كل الخطوات                                     ← <details>, closed by default
```
Opened «كل الخطوات» (an ordered list of links; the open one has `aria-current="step"`):
```
1  الاسم                       ✓ مكتملة
2  الهوية والتواصل              ! فيها مطلوب لم يُعبّأ بعد
3  العنوان   ← (الخطوة الحالية)  ○ لم تُعبّأ بعد
4  الحساب البنكي               ○ لم تُعبّأ بعد
5  جهات الاتصال للطوارئ         – اختيارية، لم تُعبّأ
6  المستندات                   ⧗ ملف قيد الفحص
7  المراجعة والإرسال
```
- Each state is a **word** with an icon beside it (icon `aria-hidden`; 1.4.1 colour is never alone).
- Each row is a link (`<a href="/prehire?step=…">` handled by `navigate`), min height 44 px.
- Native `<details>` / `<summary>`: no new component, keyboard and screen reader work as is.

### 4.3 Start screen (only on the cases of §4.1)
```
┌──────────────────────────────┐
│ ملفي قبل المباشرة             │ h1
│ [ReturnedNote]                │ only when returned (§8)
│ ما تطلبه الشركة منك           │ h2 steps.start.title (focus lands here when it opens)
│ تطلب الشركة منك هذه البيانات… │ steps.start.text
│ 1  الاسم — كما هو مكتوب…      │ ordered list: title + hint of each step, its state word when returned
│ 2  الهوية والتواصل — …         │
│ …                             │
│ [          ابدأ          ]     │ steps.start.begin → step 1; when returned: steps.start.review → review
└──────────────────────────────┘
```
The list here is text, not links: one clear action. The progress line is not shown on this screen.

## 5. Step states (for the list, the review and the resume rule)
Computed on the page from the values in memory and `space.papers` (pure function `stepState` in `stepsModel.ts`):

| State | When | Key |
|---|---|---|
| `DONE` | no required field or paper of the step is empty, and at least one value or file is there | `steps.state.DONE` |
| `EMPTY` | the step has required items and nothing at all is filled or uploaded in it yet | `steps.state.EMPTY` |
| `MISSING` | something is filled, but a required field is empty or a required paper has no file that passed the check (`paperProblem` = REQUIRED) | `steps.state.MISSING` |
| `CHECKING` | papers only: no other problem, but a required paper's file is still being checked (`paperProblem` = BEING_CHECKED) | `steps.state.CHECKING` |
| `OPTIONAL` | nothing required in the step and nothing filled | `steps.state.OPTIONAL` |

Checked in this order: EMPTY, MISSING, CHECKING, DONE, OPTIONAL (the first that matches).

"Filled" uses the existing `filled()` rule of `prehireModel.ts` (export it). The review step has no state.

Papers: `space.papers` is what the last read said. When the `papers` step is left, and when the review opens, the page
reads `GET /v1/prehire/me` again and takes **only** `space.papers` from it (never the values, never `version`: an upload
does not change `version`, see `own.rs`). **[A1]** If `Attachments.onFilesChange` already carries the check result, the
builder may use it instead of the read; the shown states must be the same.

## 6. Every step: layout, copy, focus (320 px, RTL)
### 6.1 Wireframe at 320 px (Arabic; the start edge is on the right)
```
┌──────────────────────────────┐
│ ملفي قبل المباشرة             │  h1 (as today)
│ الخطوة 3 من 7                 │  steps.progress
│ ████████░░░░░░░░░░░░░         │  bar (aria-hidden)
│ ▸ كل الخطوات                  │  <details>
│ ▸ ملاحظة الموارد البشرية       │  <details>, only while returned (§8)
│──────────────────────────────│
│ العنوان                        │  h2 of the step, tabIndex -1 (focus lands here)
│ العنوان الوطني في السعودية…    │  hint (existing sectionHint)
│ ┌ تحقق من الحقول المعلّمة. ┐   │  error summary, only after a refused save (role=alert)
│ ⟨ رقم المبنى ⟩                 │
│ ⟨ الشارع ⟩                     │  fields: one column below 640 px (today's grid-cols-1)
│ …                             │
│ [      حفظ ومتابعة      ]     │  primary, full width
│ [        السابق         ]     │  outline, full width (not on the first step)
│   حفظ والإكمال لاحقًا          │  ghost button, full width
│ لديك تغييرات غير محفوظة.       │  status line (role=status), as today
└──────────────────────────────┘
```
- From 640 px: the three buttons sit on one row, in the same order (primary at the inline-start). Fields keep today's
  two columns from `sm`.
- No sticky bottom bar (the phone keyboard covers it and it hides the error summary). No step animation.
- Long Arabic step names wrap; nothing is truncated. LTR values (IBAN, numbers, e-mail, English names) stay `dir="ltr"`
  as today. Digits are Western (design system).
- At 320 px with 200 % text the progress text, the links of the list and the buttons wrap without a side scroll (1.4.10).

### 6.2 Focus order (DOM order = reading order, RTL)
1. Shell (company name, sign out — `PrehireShell`, unchanged)
2. h1 → progress text → «كل الخطوات» summary (and its links when open) → «ملاحظة الموارد البشرية» summary (when returned)
3. Step h2 → hint → error summary (when shown) → the fields in form order → list buttons («إضافة…», «تعديل», «حذف»)
4. «حفظ ومتابعة» / «حفظ والعودة إلى المراجعة» → «السابق» → «حفظ والإكمال لاحقًا» → status line (not focusable)

Focus moves:
| Event | Focus goes to |
|---|---|
| A step opens (next, previous, a link, Back, «تعديل») | the step's h2 (`tabIndex={-1}`), and the page scrolls to the top. The h2 text is the step name; the progress text is read just before it as part of the same region (`aria-labelledby` = progress + h2) |
| A link from the review's "still missing" list (§7) | the named field's control if it has an id, else the step h2 |
| A refused save or send | the error summary (as today's `summaryRef`) |
| «حفظ والإكمال لاحقًا» succeeds | stays on the button; the status line announces `steps.savedLater` |
| The confirm dialog closes with «رجوع» | back to «إرسال ملفي للموارد البشرية» |
| A list dialog (contact, family member, qualification) closes | back to the button that opened it (u731 backlog item; do it here, it is on the same screen) |

### 6.3 A problem in another step (rule 3 of §3)
Shown in the summary box instead of `space.problems`:
`steps.problemElsewhere` with the step's title, and a link `steps.openStep` that opens that step and focuses its first
field with a problem. The same applies to a **server** 400 whose field belongs to another step (map with `codeOfPath`
→ the step that holds that code).

## 7. The review step (then send)
```
┌──────────────────────────────┐
│ الخطوة 7 من 7                 │
│ المراجعة والإرسال              │ h2
│ راجع ما أدخلته قبل الإرسال…    │ steps.hint.review
│ ┌ ملاحظة الموارد البشرية ┐     │ open here when returned (§8)
│ ┌ قبل الإرسال، أكمل ما يلي: ┐   │ only after «إرسال» was pressed with something missing (role=alert)
│ │ • الهوية والتواصل: رقم الجوال │ each line a link → that step, that field
│ │ • المستندات: صورة الهوية      │
│ └──────────────────────────┘ │
│ ── الاسم ──────── ✓ مكتملة    │ one block per step: h3 + state word
│ الاسم الأول (بالعربية): سعيد   │ only filled fields: label: value   (synthetic example)
│ …                [ تعديل ]    │ «تعديل» + sr-only step name (2.5.3 kept: the visible word is in the name)
│ ── الهوية والتواصل ─ ! فيها…   │
│ رقم الجوال: مطلوب، لم يُعبّأ    │ an empty required field: steps.review.requiredEmpty
│ ── المستندات ───── ⧗ …        │
│ صورة الهوية (مطلوب): قيد الفحص │ per paper: steps.paper.*
│ [ تحديث حالة المستندات ]       │ only while a paper is CHECKING: reads own again (§5)
│ [ إرسال ملفي للموارد البشرية ] │ existing space.send, primary, full width
│ [        السابق          ]    │
└──────────────────────────────┘
```
- Values are shown as he will send them: labels from `prehire.field.*` / `file.home.field.*`; select values in words
  (`gender.*`, nationality name); the birth date as typed with its calendar word (`docForm.calendar.*`); list entries with
  today's `ItemLine`; empty optional fields are not listed; an optional step with nothing in it shows
  `steps.state.OPTIONAL` only.
- **Send is never disabled** (a disabled button says nothing about why). Pressed with something missing: nothing is sent,
  the "still missing" box appears at the top with one link per missing item (fields from `missingForSubmit`, papers from
  `paperProblem` — today the page passes `[]` for papers; pass `space.papers` here), and focus goes to the box. **[D7]**
- Nothing missing: today's flow — save if unsaved, the confirm dialog (`space.confirm.*`), submit, the "sent" screen.
- A server 400 at submit (the server decides again) fills the same box from `spaceServerErrors`.

## 8. When HR sends the file back
The server sends the **whole** file back with one free-text reason (`own.returned.reason`, `returned_at`); it does not say
which section. So the page cannot point at a step; it points at the review, where every block can be opened.

| Where | What he sees |
|---|---|
| First load after the return (no `?step`) | **Start screen** with today's `ReturnedNote` (title, date, the reason as written, `returned.next`) at the top, then the steps list with states, then the button `steps.start.review` → the review step |
| Every data step | A closed `<details>` «ملاحظة الموارد البشرية» (`steps.returnedNote`) under the progress line; open it = the same note |
| The review step | The same note, open |
| After he sends again | Today's "sent" screen; the note is gone (the server clears `returned` when SUBMITTED) |

The reason is shown as HR wrote it, `whitespace-pre-line`, never as HTML (as today).

## 9. Build notes (one web PR)
- Files: `PrehireSpacePage.tsx` (the editor becomes the stepper), new `SpaceSteps.tsx` (progress line, step list,
  review blocks, start screen), new `stepsModel.ts` (+ `stepsModel.test.ts`); `prehireModel.ts` exports `filled`.
  `SpaceParts.tsx` keeps its controls. i18n: `packages/i18n/locales/{ar,en}/people.json` under `prehire.steps.*`.
- Lazy chunk: nothing new is imported by `App.tsx`, `PrehireShell.tsx` or any shared module; `SpaceSteps` and
  `stepsModel` are imported only by `PrehireSpacePage`. No new package; native `<details>`, a plain `div` bar, no
  Motion. The CI `check-bundle-budget` step is the proof (entry 180 kB, chunk 500 kB).
- The step is read with `useLocationSearch()` and moved with `navigate()` from `app/router.tsx`.
- Tests (vitest, CI runs them): `stepsModel.test.ts` — the PERSONAL split and its fallback, skipped empty sections,
  papers step only with papers, each state of §5, the resume rule of §4.1, an unknown `?step`. `prehireSpace.test.tsx` —
  «حفظ ومتابعة» saves only when changed and opens the next step with focus on its h2; a format problem in another step
  stays and names it; «السابق» sends nothing and keeps the entries; Back in history returns to the earlier step; the
  review lists a missing required field and its link opens the step on that field; send from the review (dialog, submit);
  a returned file opens the start screen with the reason and its button opens the review; Arabic and English render.
- Manual check for the reviewer (no local browser here): 320 px RTL and LTR, 200 % zoom, keyboard only, a screen reader
  pass on step change.

## 10. Decisions and assumptions
| # | Decision / assumption | Why |
|---|---|---|
| D1 | Required fields are checked only at sending; moving on is never blocked | He may not have the IBAN or a paper today; save and continue later is the point |
| D2 | PERSONAL splits into names + identity when both groups are asked | 16 fields on one phone screen is the long page we are removing |
| D3 | A step opened from the review returns to the review after saving | Avoids walking through every later step to send |
| D4 | Previous / step links / Back do not save, and do not check | A move must never fail; entries stay in memory and the unsaved line + tab guard stay |
| D5 | Enter saves and stays | A phone "Go" key must not jump to another step |
| D6 | Resume at the first step that is MISSING or EMPTY, else the review | The server keeps no "last step"; this is the useful place anyway |
| D7 | Send is never disabled; missing items are listed as links | A disabled button gives no reason (QUALITY E, our own rule in earlier reviews) |
| A1 | Reading `GET /v1/prehire/me` again for paper states while values are unsaved is safe: only `space.papers` is taken, an upload does not change `version` | `own.rs` adds 1 to `version` only in save / submit / return / publish |
| A2 | "Nothing saved yet" = `own.data` has no non-null value and no paper has a file | No server flag for it |

Out of this spec (ideas for later, not this PR): HR returning **one** section with its own note (needs a server change;
then §8 can point at the step); a per-step "last saved" time.

## 11. Copy (new keys under `people:prehire.steps.`)
i18next form; no count needs a plural here (the "still missing" box lists items, it does not count them).

| Key | ar | en |
|---|---|---|
| `progress` | الخطوة {{n}} من {{total}} | Step {{n}} of {{total}} |
| `allSteps` | كل الخطوات | All steps |
| `current` (sr-only after the open step in the list) | (الخطوة الحالية) | (current step) |
| `title.names` | الاسم | Name |
| `hint.names` | كما هو مكتوب في الهوية أو الجواز. | As written on your ID or passport. |
| `title.identity` | الهوية والتواصل | ID and contact |
| `hint.identity` | الجنسية وتاريخ الميلاد وأرقام الهوية والجوال والبريد الشخصي. | Nationality, date of birth, ID numbers, mobile and personal e-mail. |
| `title.review` | المراجعة والإرسال | Review and send |
| `hint.review` | راجع ما أدخلته قبل الإرسال، ويمكنك فتح أي خطوة لتعديلها. | Check what you entered before sending; you can open any step to change it. |
| `state.DONE` | مكتملة | Complete |
| `state.MISSING` | فيها مطلوب لم يُعبّأ بعد | Something required is still empty |
| `state.CHECKING` | ملف قيد الفحص | A file is being checked |
| `state.OPTIONAL` | اختيارية، لم تُعبّأ | Optional, not filled |
| `state.EMPTY` | لم تُعبّأ بعد | Not filled yet |
| `next` | حفظ ومتابعة | Save and continue |
| `backToReview` | حفظ والعودة إلى المراجعة | Save and return to review |
| `previous` | السابق | Previous |
| `saveLater` | حفظ والإكمال لاحقًا | Save and finish later |
| `savedLater` | حُفظ ما أدخلته. للعودة لاحقًا سجّل الدخول بالطريقة نفسها التي دخلت بها الآن. | Saved. To come back later, sign in the same way you did now. |
| `problemElsewhere` | لم يُحفظ شيء: في خطوة «{{step}}» قيمة غير مقبولة. | Nothing was saved: the step “{{step}}” has a value that is not accepted. |
| `openStep` | فتح خطوة «{{step}}» | Open “{{step}}” |
| `start.title` | ما تطلبه الشركة منك | What the company asks of you |
| `start.text` | تطلب الشركة منك هذه البيانات قبل مباشرة العمل. يُحفظ ما تدخله حين تضغط «حفظ ومتابعة» أو «حفظ والإكمال لاحقًا»، ولا يصل إلى ملفك الوظيفي قبل أن تراجعه الموارد البشرية. | The company asks you for these details before you start work. What you enter is saved when you press Save and continue or Save and finish later, and it reaches your employee file only after HR has reviewed it. |
| `start.begin` | ابدأ | Start |
| `start.review` | مراجعة ملفي | Review my file |
| `returnedNote` | ملاحظة الموارد البشرية عند إعادة الملف | HR's note when the file was sent back |
| `review.edit` | تعديل | Edit |
| `review.editStep` (sr-only after «تعديل») | : {{step}} | : {{step}} |
| `review.requiredEmpty` | مطلوب، لم يُعبّأ | Required, empty |
| `review.missingTitle` | قبل الإرسال، أكمل ما يلي أو صحّحه: | Before sending, complete or correct the following: |
| `review.missingItem` | {{step}}: {{item}} | {{step}}: {{item}} |
| `review.checkingItem` (a paper still being checked) | {{step}}: {{item}} — قيد الفحص، انتظر قليلًا ثم اضغط «تحديث حالة المستندات». | {{step}}: {{item}} — still being checked; wait a little, then press Refresh document status. |
| `review.nothing` | لا شيء مُدخل في هذه الخطوة. | Nothing entered in this step. |
| `paper.CLEAN` | مرفوع وتم فحصه | Uploaded and checked |
| `paper.CHECKING` | قيد الفحص | Being checked |
| `paper.NONE` | لم يُرفع ملف مقبول بعد | No accepted file yet |
| `paper.requiredTag` | (مطلوب) | (required) |
| `refreshPapers` | تحديث حالة المستندات | Refresh document status |
| `papersSaved` (under the buttons of the papers step) | تُرفع المستندات فور اختيارها، ولا تحتاج إلى حفظ. | Documents upload as soon as you choose them; there is nothing to save. |

Changed existing keys (the page now saves on moving, so these two sentences were no longer true):
| Key | ar | en |
|---|---|---|
| `space.formSubtitle` | عبّئ ما تعرفه خطوة بخطوة، ويمكنك العودة لاحقًا. في آخر خطوة تراجع ملفك وترسله للموارد البشرية. | Fill what you know step by step; you can come back later. In the last step you review your file and send it to HR. |
| `space.howSaved` | يُحفظ ما تكتبه حين تضغط «حفظ ومتابعة» أو «حفظ والإكمال لاحقًا». | What you type is kept when you press Save and continue or Save and finish later. |
| `space.howSavedPapers` | يُحفظ ما تكتبه حين تضغط «حفظ ومتابعة» أو «حفظ والإكمال لاحقًا». تُرفع المستندات فور اختيارها. | What you type is kept when you press Save and continue or Save and finish later. Documents upload as soon as you choose them. |

Unused after this PR: `space.save` («حفظ») — remove it with the old single-page editor; and `space.howSavedPapers`
(the papers step uses `steps.papersSaved`, v1.1).
