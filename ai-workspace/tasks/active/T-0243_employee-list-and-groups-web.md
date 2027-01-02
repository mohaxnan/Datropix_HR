# T-0243 — Employee list parity and groups slice 2: the web screens

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · employee list (`phases/ROADMAP_CORE_HR.md`, employee file row 2 = T-0210) and employee groups (row 8 = T-0172) |
| Deliverable | Build-ready web slices W1–W5 for the servers of T-0239 (employee list) and T-0240 (groups slice 2) |
| Role | card by claude-ux; builder claude-web |
| Owner | claude-ux (card); each slice is claimed by claude-web |
| Status | ACTIVE — W1–W3 claimed by claude-web 2026-12-21 (branch `task/T-0243-w1-w3-employee-list`, stacked on T-0239 #581); W4, W5 not started |
| Priority | P1 (parity gap map 2026-12-20, items 1 and 3) |
| Depends on | W1–W3: T-0239 merged (branch `task/T-0239-employee-list`, read at 7f7a7203). W4: T-0240 merged (branch `task/T-0240-groups-slice2`, WIP read at c79651dc). W5: a server addition that does not exist yet (see "What the servers must still add", S1). **Lock:** T-0210 (active) still holds `web/src/modules/people/**`; claude-orch narrows or closes it before W1 starts |
| Reviewer | claude-qa (each slice); claude-ux signs the area (copy, RTL, accessibility) |
| Branch | card: `ux/T-0243-employee-list-groups-web`; slices: `task/T-0243-w<N>-<slug>` |
| Rows closed | none new: the web half of T-0239 (employee list parity) and T-0240 (groups slice 2); deepens T-0210 row 2 and T-0172 row 8 |
| Created / Started | 2026-12-21 / 2026-12-21 |

Sources (read before building): the private parity gap map of 2026-12-20 (item 3, employee list; item 1, groups), the
private answers to orch A1–A4 and C1–C4 with the live look at the group builder, and the private employee understanding
notes, section 2 (private: Datropix_HR-private/ai-workspace/knowledge/jisr/, see PRIVATE-REPO.md). Nothing below copies the
reference's screens or wording: it describes OUR behaviour in our own words. Server truth = the two branch contracts named
above; where the branch changes before merge, the merged contract wins and this card is corrected in the same PR.

## Goal (one line)
An HR person opens the employee list and sees at once how many are new, on probation, under notice, gone, with documents
due or never signed in; one click on a number shows those people; he chooses, orders and sorts his columns (salary only if
he may see pay), keeps the whole arrangement as a named view, and downloads exactly what he sees. In groups he names a main
manager and extra managers and builds members from "everyone under this person" and the company's own choice fields.

## What exists today (main 130619ce, code read, nothing run)
- `web/src/modules/people/EmployeesPage.tsx` (T-0210, T-0238): search; entity / unit / status selects; "more filters"
  (position, manager, location, nationality, contract end range, company-field conditions); column panel
  (`components/common/ColumnPanel`, arrows to reorder, remembered per membership in localStorage, `listModel.ts`);
  Previous / Next paging over a cursor stack, 25 a page, "N employees" from the page alone; Excel download of the filter
  with the shown columns (`exportEmployees`, 10,000 limit message); refusal handling of PERSONAL fields (`refusedListFields`).
- `web/src/modules/people/groups/**` (T-0172): list with member count and manager line; editor with name, description,
  ONE manager (`ManagerSelect`), kind DYNAMIC / STATIC, include sets and exclude sets (OR between sets, AND inside),
  people added and left out by name (`PeoplePicker`), live preview with the reason of each member, "used by", delete.
  Every server refusal lands on its field through the contract path (`groupModel.ts`).
- i18n: `packages/i18n/locales/{ar,en}/people.json` keys `list.*`, `groups.*`, `fields.*`.

## What the servers give (contract on the two branches)
- T-0239 — `GET /v1/people/employees` gains `employment_state`, `document_expiry` + `expiry_document` +
  `expiry_within_days`, `payment_details`, `contract_type`, `hire_date_from/to`, `group_id`, `user_account`, `columns`
  (on-request columns), `sort` + `descending`; each row gains `employment_states[]`, `has_iban`, `has_user_account`,
  `probation_end_date`, `id_expiry_date`, `passport_expiry_date` and the on-request values; the page gains `limited`.
  `GET /v1/people/employees/counts` → `all, active, new, probation, notice, terminated, documents, without_user_account,
  limited` among what the other filters find. `GET/POST /v1/people/employee-views`, `PUT/DELETE …/{view_id}?expected_version`
  (private by default, `shared` needs company-wide `people.employee.write`, ≤ 50 a person, name unique per person, `q` never
  stored, `mine` tells whose). `GET /v1/people/employees/xlsx` takes the same filters + `sort` and every registry column.
- T-0240 — `GroupInput.extra_manager_ids` (0–10, only with a main manager, never the main one); `Group` /
  `GroupSummary.extra_managers[]`; `member_count` may be null (a PERSONAL field the reader may not read); new condition
  fields `UNDER_EMPLOYEE` (`ids`, 1–50 employees, any depth, nobody under himself) and `CUSTOM_FIELD` (`field_id` + `values`
  = 1–100 choice ids of an active SINGLE_CHOICE / MULTI_CHOICE field); 403 on save / preview / members for a PERSONAL field
  without `people.personal.read`. The include / exclude logic of T-0172 is unchanged.

## Decisions (taken here; claude-orch may overrule)
| # | Decision | Why |
|---|----------|-----|
| D1 | The count cards and the "employment state" select are ONE control: a card click sets the same filters the select would, and the select shows the card's state. | Two controls for one question confuse; the URL stays the single truth. |
| D2 | The counts request = the list's filters **minus the filters of the card now chosen** (nothing else is dropped). | Otherwise choosing "new" turns every other card to 0. With no card chosen, the cards count inside the full filter, so "All" = the list's total. |
| D3 | Card "documents due" = `employment_state=ACTIVE` + `document_expiry=EXPIRED_OR_EXPIRING`; card "never signed in" = `employment_state=ACTIVE` + `user_account=NONE`. | The server counts both among people at work only (`m.working`); the list must show the same people as the number. |
| D4 | The old `status` select (ACTIVE / INACTIVE of the file) leaves the main row and moves into "more filters" as «حالة الملف»; old links with `?status=` still work. | HR asks about the day's situation (state), not the file flag; the two side by side read as duplicates. |
| D5 | Identity numbers and mobile are shown in full in their column (no `•••• 4821`). Their columns are offered only to who may see them, the panel says that showing them is recorded, and the header carries a small lock icon. | Choosing the column is the "reveal" of design-system §4, and the server audits each page that shows them. Masking again would make the column useless for checking IDs. |
| D6 | A saved view restores columns (standard ones in their order, then the company's own fields in theirs), filters and sort; it never restores a search, and applying a view clears the search box. | The server stores no `q` (it may be a name or an ID number) and no `field:` codes in `columns`. |
| D7 | The last view a person applied is remembered in localStorage per membership (`datropix.people.list.view.<membership>`); no server "default view". | Same place as the remembered columns; no new server field needed. |
| D8 | Sharing a view is offered only when `can(employeeWrite)`; a 403 on share (right not company-wide) keeps the view private and says why. | The web knows the right, not its scope. |
| D9 | Columns that need `people.employee.read` for the whole company (ID / passport number, reason of leaving) are offered only after a list answer with `limited: false`; personal columns only with `can(personalRead)`. A shared view that names a column the reader may not see loses it on apply, with a one-line notice. | The server's 403 on `columns` names no column; the web must not ask for what it will be refused. |
| D10 | Groups: choosing as main manager someone who is an extra manager moves him (removed from the extras, announced); clearing the main manager with extras left blocks saving with an inline message, nothing is moved silently. | The server refuses both shapes; the person decides who is main. |
| D11 | Groups: a saved group whose condition reads a PERSONAL field opens read-only for a reader without `people.personal.read`, with the reason. | Save, preview and members are all 403 for him; an editable form that can never save is a trap. |
| D12 | Page size 25 / 50 / 100, remembered with the columns; the total comes from `counts.all`. | Paging over a few thousand people needs a known total ("26–50 of 312"). |

---

## W1 — Employee list: count cards, states, new filters, sort, paging (waits for T-0239 merge)

### Wireframe (RTL: start = right)
```
┌ الموظفون ─────────────────────────────────────────── [استيراد من جسر] [+ إضافة موظف] ┐
│ ابحث عن موظف، أو صفِّ القائمة، واختر أعمدتها، ثم نزّلها.                              │
│ [العرض: عروضي ▾ «مندوبو جدة» (معدَّل)]                                    ← W3        │
│                                                                                      │
│ ┌الكل┐ ┌على رأس العمل┐ ┌انضموا حديثًا┐ ┌في فترة التجربة┐ ┌في فترة الإشعار┐ ┌انتهت خدمتهم┐ │
│ │312 │ │   284 ●    │ │     12     │ │      19      │ │       3      │ │     28    │ │
│ └────┘ └────────────┘ └────────────┘ └──────────────┘ └──────────────┘ └───────────┘ │
│ ┌وثائق تنتهي قريبًا┐ ┌لم يدخلوا النظام أبدًا┐       (row scrolls sideways on a phone)  │
│ │       7         │ │         41          │                                          │
│ └─────────────────┘ └─────────────────────┘                                          │
│ ⓘ الأعداد والأسماء لمن تملك صلاحية رؤيتهم فقط.             (only when limited)        │
│                                                                                      │
│ [بحث: الاسم أو الرقم الوظيفي أو رقم الهوية______] [بحث]                               │
│ [الكيان النظامي ▾] [الإدارة ▾] [الوضع الوظيفي ▾]                                     │
│ [تصفية أخرى (3)] [مسح التصفية]                                                       │
│ التصفية الحالية: (الوضع: على رأس العمل ×) (المجموعة: مستودع جدة ×) (بلا آيبان ×)     │
│                                                                                      │
│ [الأعمدة] [نزّل العرض الحالي (Excel)]  من 1 إلى 25 من أصل 284 · مرتبة حسب تاريخ المباشرة، الأحدث أولًا │
│ ┌──────────────┬────────────┬───────────────┬──────────────────┬─────────────────┐   │
│ │ الموظف       │الرقم الوظيفي│ المسمى الوظيفي │ تاريخ المباشرة ▼ │ الوضع الوظيفي    │   │
│ ├──────────────┼────────────┼───────────────┼──────────────────┼─────────────────┤   │
│ │ <name ar>    │ E-0412     │ مندوب مبيعات   │ 02 Dec 2026      │ (انضم حديثًا)    │   │
│ │ <name en>    │            │               │                  │ (في فترة التجربة)│   │
│ └──────────────┴────────────┴───────────────┴──────────────────┴─────────────────┘   │
│ [السابق] صفحة 1 [التالي]                      عدد الصفوف في الصفحة [25 ▾]             │
└──────────────────────────────────────────────────────────────────────────────────────┘
```

### Behaviour
1. **Cards** (8): ALL, ACTIVE, NEW, PROBATION, NOTICE, TERMINATED, DOCUMENTS, NEVER_SIGNED_IN, from `countEmployees`.
   A card is a toggle button. Its filters: ALL = none of the three card filters; ACTIVE / NEW / PROBATION / NOTICE /
   TERMINATED = `employment_state`; DOCUMENTS and NEVER_SIGNED_IN as D3. The chosen card is DERIVED from the filters
   (`activeCard(filters)` in `listModel.ts`), never stored separately: exactly the card's filters set and the other two
   card filters empty → that card; none of the three set → ALL; any other mix → no card pressed. Pressing the pressed card
   (other than ALL) returns to ALL. Choosing a card resets paging. Counts follow D2.
2. **State select** «الوضع الوظيفي» in the main row: الكل / the five states. Same filter as the cards (D1).
3. **More filters** (in this order, after the existing ones): «حالة الملف» (old status, D4) · «الوثائق» (EXPIRED /
   EXPIRING / EXPIRED_OR_EXPIRING) with «أي وثيقة» (any / CONTRACT / ID / PASSPORT) and «خلال (يوم)» 1–365, default 30,
   shown only when a documents choice is made · «بيانات الدفع» (PRESENT / MISSING) · «نوع العقد» (FIXED / INDEFINITE) ·
   «تاريخ المباشرة» from / to (same range check as contract end, `rangeProblem`) · «المجموعة» (groups by Arabic / English
   name per language with their member count; hidden when the groups list is refused = the reader is not company-wide) ·
   «حساب المستخدم» (LINKED / NONE). All of them in the URL and in `EmployeeFilters`; invalid URL values are ignored as today.
4. **Active filter chips** under the filter area: one removable chip per set filter (search excluded, it has its box);
   a chip's × removes only that filter. A card's filters show as one chip named by the card.
5. **Sort**: sortable header = a button inside `<th>`; first press ascending, second descending, third returns to the default
   (employee code ascending). Sortable codes = exactly the contract list (`EMPLOYEE_CODE … PASSPORT_EXPIRY`); the sticky name
   column sorts by `NAME_AR` in Arabic, `NAME_EN` in English. Not sortable (plain header): `EMPLOYMENT_STATES`,
   `LEGAL_ENTITY`, `PAYMENT_DETAILS`, `USER_ACCOUNT`, on-request columns, company fields. Sort + `descending` in the URL;
   a change of sort resets the cursor stack. A 400 `cursor` INVALID_VALUE (a cursor of another order) → drop the cursor,
   reload page 1, no message. A 400 `sort` INVALID_VALUE (an old link) → default sort, no message.
6. **Paging**: Previous / Next as today; the line «من {{from}} إلى {{to}} من أصل {{total}}» uses `counts.all`; while the
   counts load, the old "range" sentence stays. Page size 25 / 50 / 100 (D12).
7. **States column** `EMPLOYMENT_STATES` (new column, offered by default after STATUS): badges in the order NEW,
   PROBATION, NOTICE; «على رأس العمل» only when ACTIVE stands alone; «انتهت الخدمة» for TERMINATED. Badge colours from tokens:
   NEW = info, PROBATION = warning, NOTICE = warning (stronger border), TERMINATED = neutral, ACTIVE = success. The text is
   always present; colour never carries the meaning alone.
8. **Default columns** for a person with nothing remembered: EMPLOYEE_CODE, POSITION, ORG_UNIT, LEGAL_ENTITY, HIRE_DATE,
   EMPLOYMENT_STATES (STATUS leaves the defaults; it stays offered).

### States
| State | What the person sees |
|-------|----------------------|
| Loading (first) | Card skeletons (8 grey tiles, no numbers) + table skeleton (`LoadingState lines={6}`) |
| Loading (filter change) | Cards keep old numbers dimmed with `aria-busy="true"`; table skeleton |
| Counts failed, list fine | Cards replaced by one line «تعذّر حساب الأعداد.» + [إعادة المحاولة]; the list works; paging line falls back to the page range |
| List failed | `ApiFailureState` with retry (as today); cards stay |
| No employees at all (ALL = 0, no filter) | Existing empty state with «إضافة موظف» / import |
| Filter finds nobody | Existing «لا نتائج مطابقة»; when a card is pressed, the card-specific sentence (copy `list.cards.none.*`) |
| No right (`people.employee.read` missing, 403) | The app's permission-denied state; no cards |
| `limited: true` (list or counts) | Info line `list.limited` under the cards; nothing else changes |
| 400 `group_id` NOT_FOUND (group deleted, old link or view) | Warning `list.groupGone` + [إزالة تصفية المجموعة] |
| 400 `hire_date_*` / `contract_end_*` reversed | Caught before sending (field error `list.reversed`); never reaches the server |
| 400 `expiry_within_days` out of range | Field error `list.filter.withinDaysRange`; not sent |
| 403 on PERSONAL field condition / column | Existing `refusedListFields` path, unchanged |

### Copy (people namespace; Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| `list.cards.label` | عدد الموظفين حسب الوضع | Employees by situation |
| `list.cards.ALL` | الكل | All |
| `list.cards.ACTIVE` | على رأس العمل | At work |
| `list.cards.NEW` | انضموا حديثًا | Joined recently |
| `list.cards.NEW_hint` | خلال آخر 30 يومًا | In the last 30 days |
| `list.cards.PROBATION` | في فترة التجربة | On probation |
| `list.cards.NOTICE` | في فترة الإشعار | Under notice |
| `list.cards.NOTICE_hint` | حُدِّد آخر يوم عمل ولم يأتِ بعد | Last working day set, not reached |
| `list.cards.TERMINATED` | انتهت خدمتهم | Service ended |
| `list.cards.DOCUMENTS` | وثائق تنتهي قريبًا | Documents due |
| `list.cards.DOCUMENTS_hint` | منتهية أو تنتهي خلال {{days}} يومًا | Expired or ending within {{days}} days |
| `list.cards.NEVER_SIGNED_IN` | لم يدخلوا النظام أبدًا | Never signed in |
| `list.cards.NEVER_SIGNED_IN_hint` | على رأس العمل ولم يسجّلوا الدخول ولو مرة | At work, never signed in |
| `list.cards.failed` | تعذّر حساب الأعداد. | The numbers could not be counted. |
| `list.cards.none.NEW` | لم ينضم أحد خلال آخر 30 يومًا ضمن التصفية الحالية. | Nobody joined in the last 30 days within this filter. |
| `list.cards.none.PROBATION` | لا أحد في فترة التجربة ضمن التصفية الحالية. | Nobody is on probation within this filter. |
| `list.cards.none.NOTICE` | لا أحد في فترة الإشعار ضمن التصفية الحالية. | Nobody is under notice within this filter. |
| `list.cards.none.TERMINATED` | لا أحد انتهت خدمته ضمن التصفية الحالية. | Nobody whose service ended within this filter. |
| `list.cards.none.DOCUMENTS` | لا وثائق منتهية أو قريبة الانتهاء ضمن التصفية الحالية. | No documents due within this filter. |
| `list.cards.none.NEVER_SIGNED_IN` | كل من على رأس العمل دخل النظام مرة على الأقل. | Everyone at work has signed in at least once. |
| `list.limited` | الأعداد والأسماء هنا لمن تملك صلاحية رؤيتهم فقط. | Numbers and names cover only the people you may see. |
| `list.state.label` | الوضع الوظيفي | Situation |
| `list.state.ACTIVE` | على رأس العمل | At work |
| `list.state.NEW` | انضم حديثًا | Joined recently |
| `list.state.PROBATION` | في فترة التجربة | On probation |
| `list.state.NOTICE` | في فترة الإشعار | Under notice |
| `list.state.TERMINATED` | انتهت الخدمة | Service ended |
| `list.fileStatus` | حالة الملف | File status |
| `list.fileStatusHint` | نشط أو غير نشط في الملف، دون النظر إلى التواريخ. للوضع اليومي استعمل «الوضع الوظيفي». | Active or inactive in the file, regardless of dates. For today's situation use "Situation". |
| `list.filter.documents` | الوثائق | Documents |
| `list.filter.documents.EXPIRED` | منتهية | Expired |
| `list.filter.documents.EXPIRING` | تنتهي قريبًا | Ending soon |
| `list.filter.documents.EXPIRED_OR_EXPIRING` | منتهية أو تنتهي قريبًا | Expired or ending soon |
| `list.filter.whichDocument` | أي وثيقة | Which document |
| `list.filter.whichDocument.ANY` | أيٌّ منها | Any of them |
| `list.filter.whichDocument.CONTRACT` | العقد | Contract |
| `list.filter.whichDocument.ID` | الهوية / الإقامة | National ID / iqama |
| `list.filter.whichDocument.PASSPORT` | جواز السفر | Passport |
| `list.filter.withinDays` | خلال (يوم) | Within (days) |
| `list.filter.withinDaysRange` | اكتب عددًا من 1 إلى 365. | Enter a number from 1 to 365. |
| `list.filter.payment` | بيانات الدفع | Payment details |
| `list.filter.payment.PRESENT` | الآيبان مسجّل | IBAN on file |
| `list.filter.payment.MISSING` | بلا آيبان | No IBAN |
| `list.filter.contractType` | نوع العقد | Contract type |
| `list.filter.hireDate` | تاريخ المباشرة | Start date |
| `list.filter.group` | المجموعة | Group |
| `list.filter.groupOption` | {{name}} ({{count}}) | {{name}} ({{count}}) |
| `list.filter.groupHint` | أعضاؤها اليوم. | Its members today. |
| `list.filter.account` | حساب المستخدم | User account |
| `list.filter.account.LINKED` | دخل النظام | Has signed in |
| `list.filter.account.NONE` | لم يدخل أبدًا | Never signed in |
| `list.chips.label` | التصفية الحالية | Current filter |
| `list.chips.remove` | إزالة تصفية «{{name}}» | Remove filter "{{name}}" |
| `list.groupGone` | المجموعة المختارة في التصفية لم تعد موجودة. | The group in this filter no longer exists. |
| `list.groupGoneAction` | إزالة تصفية المجموعة | Remove the group filter |
| `list.sort.by` | فرز حسب {{column}} | Sort by {{column}} |
| `list.sort.status_asc` | مرتبة حسب {{column}}، تصاعديًا | Sorted by {{column}}, ascending |
| `list.sort.status_desc` | مرتبة حسب {{column}}، تنازليًا | Sorted by {{column}}, descending |
| `list.sort.emptyLast` | الخانات الفارغة في الآخر دائمًا. | Empty cells always come last. |
| `list.rangeOf` | من {{from}} إلى {{to}} من أصل {{total}} | {{from}}–{{to}} of {{total}} |
| `list.pageSize` | عدد الصفوف في الصفحة | Rows per page |
| `list.col.EMPLOYMENT_STATES` | الوضع الوظيفي | Situation |

### Accessibility
- Cards: `<div role="group" aria-labelledby>` titled `list.cards.label`; each card a `<button aria-pressed>` whose name reads
  "على رأس العمل، 284" (label then number; the hint via `aria-describedby`). Tab order follows reading order (start → end).
  Minimum 44 × 44 px; on a phone the row scrolls sideways (`overflow-x-auto`, snap), never wraps into 4 rows.
- Number changes are NOT announced (they change on every filter); the table's `role="status"` line announces the range.
- Sort buttons: `<th aria-sort="ascending|descending">` only on the sorted column; the button's name = `list.sort.by`;
  the arrow icon `aria-hidden`; after a change the status line says `list.sort.status_*`.
- Chips: a list (`<ul aria-label={list.chips.label}>`); each × is a button named `list.chips.remove`; after removal focus
  goes to the next chip, else to «مسح التصفية», else to the search box.
- Badges: text + colour; contrast ≥ 4.5:1 on light and dark tokens. Dates `whitespace-nowrap`; codes and IBAN-like values
  in `<bdi dir="ltr">`.
- Keyboard: every control reachable; the table region stays focusable for sideways scroll (exists).

### Acceptance (W1)
- [ ] Each card's number equals the list total after pressing it (8 cases, with and without another filter set).
- [ ] Pressing NEW then TERMINATED leaves only TERMINATED pressed; the counts request never carries the pressed card's filters.
- [ ] DOCUMENTS card sends `employment_state=ACTIVE&document_expiry=EXPIRED_OR_EXPIRING`; NEVER_SIGNED_IN sends `employment_state=ACTIVE&user_account=NONE`.
- [ ] Every new filter is in the URL, survives reload, and an invalid URL value is ignored.
- [ ] Sort by each sortable code both ways; paging after a sort change starts at page 1; a stale cursor recovers silently.
- [ ] "من 1 إلى 25 من أصل N" uses `counts.all`; counts failing leaves the list usable.
- [ ] Limited reader sees the info line; a company-wide reader does not.
- [ ] Group filter hidden when the groups list is refused; a deleted group in the URL shows `list.groupGone` with its action.
- [ ] Arabic RTL and English LTR render tests; axe clean on the page in both.

---

## W2 — Columns (permission-aware) and download of the current view (waits for T-0239 merge)

### Column panel (extends `ColumnPanel`, groups under their own titles)
```
┌ الأعمدة ───────────────────────────────────────────┐
│ الظاهرة (بترتيبها)                                  │
│  [x] الرقم الوظيفي          [↑][↓]                   │
│  [x] الوضع الوظيفي          [↑][↓]                   │
│ مخفية                                              │
│  عامة: [ ] نهاية فترة التجربة  [ ] انتهاء الهوية / الإقامة │
│        [ ] انتهاء الجواز  [ ] بيانات الدفع  [ ] حساب المستخدم │
│  بيانات شخصية 🔒: [ ] الجوال [ ] البريد الشخصي [ ] تاريخ الميلاد │
│  بيانات الهوية 🔒: [ ] رقم الهوية / الإقامة [ ] رقم الجواز [ ] سبب ترك العمل │
│  حقول الشركة: …                                     │
│ 🔒 عرض هذه الأعمدة يُسجَّل في سجل المراجعة.          │
│ [الأعمدة الافتراضية]                                │
└────────────────────────────────────────────────────┘
```
- New `LIST_COLUMNS` codes: `EMPLOYMENT_STATES`, `PROBATION_END`, `ID_EXPIRY`, `PASSPORT_EXPIRY`, `PAYMENT_DETAILS`,
  `USER_ACCOUNT`; on-request: `MOBILE`, `PERSONAL_EMAIL`, `BIRTH_DATE` (personal) and `ID_NUMBER`, `PASSPORT_NUMBER`,
  `LEAVING_REASON` (whole-company readers) — D9 decides when they are offered. `NAME_EN` stays inside the name cell.
- The list sends `columns=<on-request codes shown>` only (other codes are always filled). Cells: `PAYMENT_DETAILS` /
  `USER_ACCOUNT` as words, the numbers and mobile in `<bdi dir="ltr">`, dates with the date formatter, empty = `NotSet`.
- A remembered on-request column the reader may no longer see is dropped from the request and from the shown list, with
  the notice `list.colsDropped` once (no 403 loop).
- **Download** = the existing `Download` component, now with `sort` + `descending` + every new filter + the shown standard
  columns in order (`fileColumns`) + `custom_columns`. Button text `list.downloadView`. 403 on columns → the same notice as
  the list (it cannot happen after D9 unless rights changed meanwhile) → `SaveFailureMessage`. 400 `TOO_MANY_ROWS` → existing
  `list.tooMany`.

### Copy
| Key | Arabic | English |
|-----|--------|---------|
| `list.col.PROBATION_END` | نهاية فترة التجربة | Probation end |
| `list.col.ID_EXPIRY` | انتهاء الهوية / الإقامة | ID / iqama expiry |
| `list.col.PASSPORT_EXPIRY` | انتهاء الجواز | Passport expiry |
| `list.col.PAYMENT_DETAILS` | بيانات الدفع | Payment details |
| `list.col.USER_ACCOUNT` | حساب المستخدم | User account |
| `list.col.MOBILE` | الجوال | Mobile |
| `list.col.PERSONAL_EMAIL` | البريد الشخصي | Personal email |
| `list.col.BIRTH_DATE` | تاريخ الميلاد | Birth date |
| `list.col.ID_NUMBER` | رقم الهوية / الإقامة | ID / iqama number |
| `list.col.PASSPORT_NUMBER` | رقم الجواز | Passport number |
| `list.col.LEAVING_REASON` | سبب ترك العمل | Reason for leaving |
| `list.cell.iban.PRESENT` | مسجّلة | On file |
| `list.cell.iban.MISSING` | غير مسجّلة | Missing |
| `list.cell.account.LINKED` | دخل النظام | Signed in |
| `list.cell.account.NONE` | لم يدخل أبدًا | Never |
| `list.colGroup.general` | عامة | General |
| `list.colGroup.personal` | بيانات شخصية | Personal data |
| `list.colGroup.identity` | بيانات الهوية | Identity data |
| `list.colAudited` | عرض هذه الأعمدة يُسجَّل في سجل المراجعة. | Showing these columns is recorded in the audit log. |
| `list.colLocked` | عمود محمي | Protected column |
| `list.colsDropped_one` | أُخفي عمود لأنه يحتاج صلاحية لا تملكها. | One column was hidden: it needs a right you do not hold. |
| `list.colsDropped_other` | أُخفيت {{count}} أعمدة لأنها تحتاج صلاحية لا تملكها. | {{count}} columns were hidden: they need a right you do not hold. |
| `list.downloadView` | نزّل العرض الحالي (Excel) | Download this view (Excel) |
| `list.downloadHint` (changed) | يشمل كل من تنطبق عليهم التصفية بالترتيب الظاهر، لا هذه الصفحة فقط، وبالأعمدة الظاهرة وترتيبها. | Everyone the filter finds, in the order shown, not only this page, with the shown columns in their order. |

(Arabic plurals: use the six i18next forms for `colsDropped` like `list.total_*`.)

### Accessibility
- The lock icon is `aria-hidden`; the header gets `title` + visually hidden `list.colLocked` so a screen reader hears it.
- Group titles in the panel are `<legend>`s of their own `<fieldset>`; focus follows a moved column (exists).

### Acceptance (W2)
- [ ] Without `people.personal.read` the personal group is not offered; without a company-wide read the identity group is not.
- [ ] Each new column renders its value and its empty form; numbers stay LTR inside RTL.
- [ ] A remembered protected column after losing the right: dropped once with the notice; no 403 shown.
- [ ] The downloaded file's request carries the same filters, sort and columns as the screen (assert the query string).

---

## W3 — Saved views (waits for T-0239 merge)

### Wireframe
```
[العرض: «مندوبو جدة» (معدَّل) ▾]
 ┌──────────────────────────────────────────┐
 │ العرض الافتراضي                           │
 │ ── عروضي ──                               │
 │ ✓ مندوبو جدة                              │
 │   عقود تنتهي هذا الربع                    │
 │ ── عروض مشتركة مع الشركة ──               │
 │   المستودعات (من: <name>)                 │
 │ ──────────                                │
 │ حفظ التعديلات على «مندوبو جدة»            │  (mine + changed only)
 │ حفظ كعرض جديد…                            │
 │ إعادة تسمية «مندوبو جدة»…                 │  (mine only)
 │ مشاركة مع الشركة / إيقاف المشاركة          │  (mine + can(employeeWrite))
 │ حذف «مندوبو جدة»…                         │  (mine only)
 └──────────────────────────────────────────┘

┌ حفظ كعرض جديد ─────────────────────────┐
│ اسم العرض [______________] (1–100)       │
│ يحفظ الأعمدة وترتيبها والتصفية والفرز.   │
│ لا يحفظ نص البحث.                        │
│ [ ] مشاركته مع كل من يرى قائمة الموظفين   │  (can(employeeWrite) only)
│                     [إلغاء] [حفظ العرض]   │
└─────────────────────────────────────────┘
```
- The menu is the existing shadcn `DropdownMenu`; dialogs use `components/ui/dialog`. Calls through the generated client
  only (`listEmployeeViews`, `createEmployeeView`, `updateEmployeeView`, `deleteEmployeeView`) in `peopleApi.ts`.
- Applying a view: columns (D6), filters (`EmployeeListParams` → `EmployeeFilters`; unknown values ignored), sort; search
  cleared; cursor reset; URL gets `?view=<id>` plus the filters; D7 remembers the id. "Modified" = current columns /
  filters / sort differ from the view's (compare normalised forms; search does not count).
- "Save changes" = PUT with `expected_version` (full replace: name, shared, columns, filters, sort). Rename = PUT with the
  new name. Delete = DELETE with `expected_version` after a confirm dialog. Share toggle = PUT with `shared` flipped.
- Another person's shared view: applies like mine; offers only "save as new" (a copy under a name of mine).
- `?view=<id>` that is gone (404 on apply or not in the list): the list opens with the URL's filters and the notice
  `list.views.gone`; the remembered id is forgotten.

### States
| State | What the person sees |
|-------|----------------------|
| Views loading | Button shows `list.views.button` disabled with a spinner icon (`aria-busy`) |
| Views failed | Button stays; the menu shows `list.views.failed` + [إعادة المحاولة]; the list works |
| No views | Menu holds «العرض الافتراضي», `list.views.none` and «حفظ كعرض جديد…» |
| 400 `name` REQUIRED / TOO_LONG | Field error `list.views.error.name` |
| 409 `name` DUPLICATE | Field error `list.views.error.nameTaken` |
| 400 `name` TOO_MANY (50) | Dialog message `list.views.error.tooMany` |
| 400 `filters.q` NOT_ALLOWED | Cannot happen (never sent); if it does, generic save failure |
| 400 `filters.<name>` / `columns` / `sort.column` | Generic `SaveFailureMessage` (the screen built them; a bug if seen) |
| 403 on `shared` | Dialog message `list.views.error.shareRefused`; the checkbox unticks; [حفظ لي فقط] |
| 403 change of another's shared view | `list.views.error.notYours` + [حفظ كعرض جديد…] |
| 404 view | `list.views.gone`; the menu reloads |
| 409 `expected_version` STALE_VERSION | `list.views.error.stale` + [إعادة تحميل العروض]; nothing saved |
| Saved / deleted | `role="status"` line `list.views.saved` / `list.views.deleted` |

### Copy
| Key | Arabic | English |
|-----|--------|---------|
| `list.views.button` | العروض المحفوظة | Saved views |
| `list.views.current` | العرض: «{{name}}» | View: "{{name}}" |
| `list.views.modified` | (معدَّل) | (changed) |
| `list.views.default` | العرض الافتراضي | Default view |
| `list.views.mine` | عروضي | My views |
| `list.views.shared` | عروض مشتركة مع الشركة | Shared with the company |
| `list.views.by` | من: {{name}} | By: {{name}} |
| `list.views.none` | لا توجد عروض محفوظة بعد. رتّب القائمة كما تحب ثم احفظها باسم. | No saved views yet. Arrange the list, then save it under a name. |
| `list.views.saveChanges` | حفظ التعديلات على «{{name}}» | Save changes to "{{name}}" |
| `list.views.saveNew` | حفظ كعرض جديد… | Save as a new view… |
| `list.views.rename` | إعادة تسمية «{{name}}»… | Rename "{{name}}"… |
| `list.views.share` | مشاركة مع الشركة | Share with the company |
| `list.views.unshare` | إيقاف المشاركة | Stop sharing |
| `list.views.delete` | حذف «{{name}}»… | Delete "{{name}}"… |
| `list.views.dialogTitle` | حفظ كعرض جديد | Save as a new view |
| `list.views.name` | اسم العرض | View name |
| `list.views.whatIsSaved` | يحفظ الأعمدة وترتيبها والتصفية والفرز. لا يحفظ نص البحث. | Saves the columns and their order, the filter and the sort. The search text is not saved. |
| `list.views.shareBox` | مشاركته مع كل من يرى قائمة الموظفين | Share with everyone who sees the employee list |
| `list.views.shareHint` | يراه غيرك ويستطيع تطبيقه، ولا يستطيع تعديله. كلٌّ يرى فيه من يملك صلاحية رؤيته فقط. | Others can apply it but not change it. Each person sees only the people he may see. |
| `list.views.saveAction` | حفظ العرض | Save view |
| `list.views.saveMineOnly` | حفظ لي فقط | Save for me only |
| `list.views.deleteTitle` | حذف «{{name}}» | Delete "{{name}}" |
| `list.views.deleteBody` | يُحذف العرض نهائيًا. لا يتغير شيء في بيانات الموظفين. | The view is deleted for good. No employee data changes. |
| `list.views.deleteConfirm` | حذف العرض | Delete view |
| `list.views.saved` | حُفظ العرض. | View saved. |
| `list.views.deleted` | حُذف العرض. | View deleted. |
| `list.views.failed` | تعذّر تحميل العروض. | Views could not be loaded. |
| `list.views.gone` | لم يعد هذا العرض موجودًا. تظهر القائمة بالتصفية الحالية. | This view no longer exists. The list shows the current filter. |
| `list.views.error.name` | اكتب اسمًا من 1 إلى 100 حرف. | Enter a name of 1 to 100 characters. |
| `list.views.error.nameTaken` | لديك عرض بهذا الاسم. اختر اسمًا آخر. | You already have a view with this name. Choose another. |
| `list.views.error.tooMany` | وصلت إلى 50 عرضًا، وهو الحد الأعلى. احذف عرضًا لا تحتاجه ثم احفظ. | You have reached 50 views, the most allowed. Delete one you do not need, then save. |
| `list.views.error.shareRefused` | المشاركة مع الشركة تحتاج صلاحية تعديل بيانات الموظفين على مستوى الشركة كلها. يمكنك حفظه لنفسك. | Sharing needs the right to edit employee data for the whole company. You can save it for yourself. |
| `list.views.error.notYours` | هذا العرض مشترك من شخص آخر، فلا يمكنك تعديله. احفظ نسخة باسم جديد. | Someone else shared this view, so you cannot change it. Save a copy under a new name. |
| `list.views.error.stale` | تغيّر هذا العرض بعد أن فتحته (ربما من نافذة أخرى)، فلم يُحفظ شيء. أعد تحميل العروض ثم كرّر. | This view changed after you opened it (maybe in another window), so nothing was saved. Reload the views and try again. |
| `list.views.reload` | إعادة تحميل العروض | Reload views |

### Accessibility
- The menu trigger's name includes the current view and "(معدَّل)"; the menu uses `role="menu"` with
  `menuitemradio` for views (`aria-checked` on the applied one) and `menuitem` for actions; section titles are
  `DropdownMenuLabel` (not focusable). Escape closes and returns focus to the trigger.
- Dialogs: focus to the name field on open, back to the trigger on close; errors linked with `aria-describedby`.
- After applying a view, the status line announces `list.views.current`.

### Acceptance (W3)
- [ ] Save, apply, change, rename, share / unshare, delete; each with its success line; version sent on every change.
- [ ] Applying a view restores columns (standard, then fields), filters and sort, clears search, resets paging.
- [ ] Another person's shared view offers only "save as new"; a private view of someone else never appears (server).
- [ ] Every refusal in the States table shows its message (tests per code: DUPLICATE, TOO_MANY, 403 share, 403 not yours, 404, 409 stale).
- [ ] `q` is never in a request body (assert in a test).

---

## W4 — Groups: several managers, two new criteria, clearer builder (waits for T-0240 merge)

### Editor (changes only; the rest of T-0172's editor stays)
```
┌ تعديل «مندوبو المنطقة الغربية» ────────────────────────────────────────────────┐
│ الاسم بالعربية [___]  الاسم بالإنجليزية [___]   وصف (اختياري) [___]           │
│ المدير الرئيسي (اختياري)  [<name> ▾]                                          │
│ مديرون إضافيون (اختياري)  [(<name> ×) (<name> ×)  ابحث عن موظف…]  2 من 10      │
│   شخص يُرجع إليه في شؤون المجموعة. لا يعني أنه يعتمد طلباتها؛ ذلك يحدده مسار الموافقة. │
│ طريقة تحديد الأعضاء  (•) حسب شروط  ( ) قائمة بالأسماء                          │
│                                                                              │
│ العضو هو: (يعمل في: المبيعات، و: تحت <name>) أو (المنطقة: الغربية)              │
│           ما لم يكن: (في فترة التجربة)                       ← plain summary    │
│                                                                              │
│ ┌ من يدخل المجموعة ───────────────────────────────────────────────────────┐   │
│ │ ┌ مجموعة الشروط 1 ─────────────────────────────────────────────────┐   │   │
│ │ │ الشرط 1 [الوحدة التنظيمية ▾]  يعمل في إحدى الوحدات [(المبيعات ×)]  │   │   │
│ │ │ و                                                                │   │   │
│ │ │ الشرط 2 [تحت موظف في التسلسل الإداري ▾]                          │   │   │
│ │ │         يقع تحت أحد هؤلاء (بأي عدد من المستويات) [(<name> ×)]    │   │   │
│ │ └──────────────────────────────────────────────────────────────────┘   │   │
│ │                               أو                                       │   │
│ │ ┌ مجموعة الشروط 2 ─────────────────────────────────────────────────┐   │   │
│ │ │ الشرط 1 [حقل من حقول الشركة ▾]  الحقل [المنطقة ▾]                  │   │   │
│ │ │         قيمته إحدى هذه [(الغربية ×) (اختر…)]                      │   │   │
│ │ └──────────────────────────────────────────────────────────────────┘   │   │
│ └──────────────────────────────────────────────────────────────────────────┘   │
│ ┌ من يُستبعد دائماً ── (same shape) ───────────────────────────────────────┐   │
│ إضافة بالاسم / استبعاد بالاسم (as today)            معاينة: من تضمهم اليوم ←    │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Behaviour
1. **Managers.** The current field is renamed «المدير الرئيسي (اختياري)». Below it, «مديرون إضافيون (اختياري)»: a
   `PeoplePicker` (max 10), disabled with `groups.field.extraNeedsMain` until a main manager is chosen. D10 for the
   two edge cases. Form value `extra_manager_ids: string[]` in `GroupValues`; `groupValues()` reads `extra_managers`.
   Local checks mirror the server (≤ 10, each once, not the main); server refusals land by path
   (`extra_manager_ids[i]`, `extra_manager_ids`, `manager_employee_id` REQUIRED).
2. **Groups list** (`GroupsPage`): the manager line becomes `groups.managersLine` (main + "and N more"); a null
   `member_count` shows `groups.countHidden` instead of a number or the "nobody" warning.
3. **UNDER_EMPLOYEE.** Added to `CONDITION_FIELDS` right after MANAGER and to `ID_FIELDS`; its input is the
   `PeoplePicker` like MANAGER (1–50). MANAGER gets a hint that it is the first level only.
4. **CUSTOM_FIELD.** Added after PROBATION. Two inputs: «الحقل» = a select of the company's ACTIVE fields of type
   SINGLE_CHOICE / MULTI_CHOICE (from `fieldsApi.list`, by position; PERSONAL ones only with `can(personalRead)`, marked
   «شخصي»); then «قيمته إحدى هذه» = `ChipPicker` of that field's options (1–100). Changing the field clears the chosen
   values. No choice field in the company → the select is replaced by `groups.condition.noChoiceFields` with a link to the
   fields page (only with `can(employeeWrite)`). `ConditionValues` gains `field_id`; `conditionInput()` sends
   `{ field, field_id, values }`.
5. **Saved condition on a field that is now archived / deleted or a choice that is gone:** shown with
   `groups.unknownItem` (exists) / `groups.condition.fieldGone`, the condition is marked with its error before saving
   (no round trip needed), and the preview says `groups.preview.invalid`.
6. **PERSONAL field, reader without `people.personal.read`** (D11): the editor opens read-only with
   `groups.personalLocked`; the preview and the members are not requested (they would be 403). If a 403 still comes on
   save / preview (rights changed meanwhile), the same message shows and nothing is lost from the form.
7. **Plain summary** above the sets, built by a pure function in `groupModel.ts` (`describeGroup(values, labels)`): each
   include set as "(A، و: B)", sets joined by «أو», then «ما لم يكن:» and the exclude sets; empty parts left out; long id
   lists shortened to the first two names + "و{{n}} غيرهم". It is a reading aid only (the preview remains the truth).

### States (new ones only)
| State | What the person sees |
|-------|----------------------|
| Fields list loading (CUSTOM_FIELD chosen) | The field select shows «جارٍ التحميل…» disabled |
| Fields list failed | `groups.condition.fieldsFailed` + [إعادة المحاولة]; other conditions unaffected |
| No choice fields | `groups.condition.noChoiceFields` (+ link if `can(employeeWrite)`, the right the fields page uses) |
| 403 personal (save / preview / members) | `groups.personalLocked` (warning), form kept |
| `member_count: null` | `groups.countHidden` in list and detail; no "nobody" warning |
| Members page 403 | `groups.membersLocked` instead of the list |

### Copy
| Key | Arabic | English |
|-----|--------|---------|
| `groups.field.manager` (changed) | المدير الرئيسي (اختياري) | Main manager (optional) |
| `groups.field.extraManagers` | مديرون إضافيون (اختياري) | Extra managers (optional) |
| `groups.field.extraCount` | {{n}} من 10 | {{n}} of 10 |
| `groups.field.extraNeedsMain` | اختر المدير الرئيسي أولًا، ثم أضف المديرين الإضافيين. | Choose the main manager first, then add extra managers. |
| `groups.field.managerHint` (changed) | أشخاص يُرجع إليهم في شؤون المجموعة. لا يعني ذلك أنهم يعتمدون طلباتها؛ من يعتمد يحدده مسار الموافقة. | People to turn to about the group. This does not make them approvers; the approval chain decides who approves. |
| `groups.movedToMain` | نُقل {{name}} من المديرين الإضافيين إلى المدير الرئيسي. | {{name}} moved from the extra managers to main manager. |
| `groups.managersLine_zero` | المدير: {{name}} | Manager: {{name}} |
| `groups.managersLine_one` | المدير: {{name}}، ومعه مدير آخر | Manager: {{name}}, and one more |
| `groups.managersLine_two` | المدير: {{name}}، ومعه مديران آخران | Manager: {{name}}, and two more |
| `groups.managersLine_few` | المدير: {{name}}، ومعه {{count}} مديرين آخرين | Manager: {{name}}, and {{count}} more |
| `groups.managersLine_many` | المدير: {{name}}، ومعه {{count}} مديرًا آخر | Manager: {{name}}, and {{count}} more |
| `groups.managersLine_other` | المدير: {{name}}، ومعه {{count}} مدير آخر | Manager: {{name}}, and {{count}} more |
| `groups.countHidden` | العدد غير ظاهر لك: تعتمد المجموعة على حقل شخصي. | Count hidden from you: the group reads a personal field. |
| `groups.personalLocked` | تعتمد هذه المجموعة على حقل شخصي، وتعديلها أو معاينة أعضائها يحتاج صلاحية قراءة البيانات الشخصية. | This group reads a personal field; editing it or previewing its members needs the right to read personal data. |
| `groups.membersLocked` | أعضاء هذه المجموعة تحددهم بيانات شخصية، ورؤيتهم تحتاج صلاحية قراءة البيانات الشخصية. | Personal data decides this group's members; seeing them needs the right to read personal data. |
| `groups.condition.fields.UNDER_EMPLOYEE` | تحت موظف في التسلسل الإداري | Under an employee in the reporting line |
| `groups.condition.fields.CUSTOM_FIELD` | حقل من حقول الشركة | A company field |
| `groups.condition.pick.UNDER_EMPLOYEE` | يقع تحت أحد هؤلاء (بأي عدد من المستويات) | Is under one of these (any number of levels) |
| `groups.condition.underHint` | يشمل من يتبعهم مباشرة ومن يتبع أولئك، وهكذا. لا يشمل الشخص المختار نفسه؛ أضفه بالاسم إن أردته. | Includes their direct reports, their reports' reports, and so on. Not the chosen person himself; add him by name if needed. |
| `groups.condition.managerHint` | المستوى الأول فقط. لكل من تحته في التسلسل اختر «تحت موظف في التسلسل الإداري». | First level only. For everyone below, choose "Under an employee in the reporting line". |
| `groups.condition.customField` | الحقل | Field |
| `groups.condition.customValues` | قيمته إحدى هذه | Its value is one of |
| `groups.condition.customMultiHint` | يكفي أن يحمل الموظف أحد الاختيارات المحددة. | Holding any one of the chosen options is enough. |
| `groups.condition.personalTag` | شخصي | Personal |
| `groups.condition.noChoiceFields` | لا توجد في الشركة حقول اختيار بعد. أضفها من «حقول الموظفين». | The company has no choice fields yet. Add them under "Employee fields". |
| `groups.condition.fieldsFailed` | تعذّر تحميل حقول الشركة. | The company fields could not be loaded. |
| `groups.condition.fieldGone` | حقل لم يعد متاحًا | A field no longer available |
| `groups.summary.label` | ملخص المجموعة | Group summary |
| `groups.summary.member` | العضو هو: | A member is: |
| `groups.summary.or` | أو | or |
| `groups.summary.and` | و: | and: |
| `groups.summary.unless` | ما لم يكن: | unless: |
| `groups.summary.more` | و{{n}} غيرهم | and {{n}} more |
| `groups.error.extraTooMany` | الحد الأعلى 10 مديرين إضافيين. | At most 10 extra managers. |
| `groups.error.extraDuplicate` | هذا الشخص مذكور مرتين، أو هو المدير الرئيسي نفسه. | This person is listed twice, or is the main manager. |
| `groups.error.mainRequired` | اختر المدير الرئيسي، أو أزل المديرين الإضافيين. | Choose the main manager, or remove the extra managers. |
| `groups.error.fieldRequired` | اختر الحقل. | Choose the field. |
| `groups.error.fieldGone` | هذا الحقل لم يعد متاحًا (حُذف أو أُرشف). اختر حقلًا آخر أو احذف الشرط. | This field is no longer available (deleted or archived). Choose another or remove the condition. |
| `groups.error.fieldNotChoice` | هذا الحقل ليس حقل اختيار. | This field is not a choice field. |
| `groups.error.pickChoices` | اختر اختيارًا واحدًا على الأقل (100 على الأكثر). | Choose at least one option (at most 100). |
| `groups.error.choiceGone` | أحد الاختيارات لم يعد موجودًا في الحقل. أزله. | One option no longer exists in the field. Remove it. |

Error map additions in `groupModel.ts` (path → key): `extra_manager_ids` TOO_MANY → `extraTooMany`;
`extra_manager_ids[i]` DUPLICATE → `extraDuplicate`, INACTIVE → `managerInactive` (exists), NOT_FOUND → `notFound` (exists);
`manager_employee_id` REQUIRED → `mainRequired`; `…conditions[j].field_id` REQUIRED / NOT_FOUND / NOT_ALLOWED →
`fieldRequired` / `fieldGone` / `fieldNotChoice`; `…conditions[j].values` INVALID_VALUE (CUSTOM_FIELD) → `pickChoices`,
NOT_FOUND → `choiceGone`; `…conditions[j].ids` for UNDER_EMPLOYEE → `pickSome` (exists).

### Accessibility
- Extra managers: the picker's combobox is labelled; when disabled, `aria-describedby` points at `extraNeedsMain`; the
  counter "2 من 10" is in the label's description, not live. `movedToMain` is announced through the page's status region.
- CUSTOM_FIELD: field select and values picker are two labelled controls inside the condition's group; the personal tag is
  text (not colour). Changing the condition type keeps focus on the type select.
- Summary: a `<p>` with `aria-labelledby` = «ملخص المجموعة»; not live (the preview's count already is).
- RTL: the "و / أو" connectors stay centred between blocks as today; names inside the summary in `<bdi>`.

### Acceptance (W4)
- [ ] Save a group with a main + 3 extra managers; reopen shows them; list shows "and 3 more" (Arabic plural forms).
- [ ] Extras disabled without a main; choosing an extra as main moves him with the announcement; clearing main with extras blocks save.
- [ ] Each server refusal code above lands on its field (one test per code, mocked answers).
- [ ] UNDER_EMPLOYEE and CUSTOM_FIELD conditions round-trip (`groupValues` ↔ `groupInput`) in `groupModel.test.ts`.
- [ ] Without `people.personal.read`: personal fields not offered; a group on one opens read-only; null count shows `countHidden`.
- [ ] `describeGroup` table tests: one set, two sets, with exclude, long id lists, unknown ids.
- [ ] T-0172 tests pass unchanged except the renamed manager label.

---

## W5 — Salary column (waits for server S1 below)
- Column «الراتب الأساسي» (and/or «إجمالي الراتب», per what S1 delivers), offered only with `can(payrollRunRead)`;
  amount per design-system §4 (`12,500.00 ر.س`, tabular, LTR in `<bdi>`); sortable only if S1 makes it sortable; in the
  panel under «بيانات الرواتب 🔒» with `list.colAudited`. Copy keys `list.col.BASIC_SALARY` = «الراتب الأساسي» /
  "Basic salary", `list.col.TOTAL_PAY` = «إجمالي الراتب» / "Total pay", `list.colGroup.pay` = «بيانات الرواتب» / "Pay data".
- Acceptance: not offered without the right; never sent without it; file and screen agree.

---

## What the servers must still add for these screens
| # | Server | What | Blocks |
|---|--------|------|--------|
| S1 | T-0239 follow-up (claude-backend, new card) | A pay column in the registry (basic salary and/or total of today's contract components), `ColumnNeed::Pay` = `payroll.run.read` (the right the pay tab uses today, `payroll::components::employee_pay`), audited like the identity columns, in list + view + file. | W5 only |
| S2 | T-0239 before merge | Correct the `exportEmployees` `columns` description: it lists only the 16 old codes, the server accepts the whole registry (incl. EMPLOYMENT_STATES, PROBATION_END, ID_EXPIRY, …). Doc drift only. | nothing (W2 builds on the server behaviour) |
| S3 | T-0239 before merge | Align the file's Arabic headers with the screen's terms (screen = the people.json words): HIRE_DATE «تاريخ المباشرة» (file says «تاريخ التعيين»), WORK_LOCATION «مكان العمل» (file «موقع العمل»), LEGAL_ENTITY: one word on both sides. "The file is what the screen shows" also for words. | nothing; quality |
| S4 | T-0239 (nice to have) | A 403 on `columns` with `details: [{ field: "columns", code: "FORBIDDEN" }]` naming the codes refused, or a small `GET /v1/people/employees/columns` answering which columns this reader may ask for. Today D9 works around it from `can()` + `limited`. | nothing |
| S5 | T-0239 (nice to have) | Let a view's `columns` hold company-field columns in place (e.g. `FIELD:<uuid>`), so a view keeps fields between standard columns as the screen shows them. Today D6 puts them after. | nothing |
| S7 | T-0239 (nice to have) | `EmployeeView.owner` (name of who shared it) so the menu can say «من: {{name}}». | nothing (line left out) |
| S6 | T-0240 before merge | Nothing missing for W4. Check: the WIP has an uncommitted change in `groups_db.rs`; the contract shown here is the WIP's. | — |

## Not in this card (stated, not forgotten)
- Bulk actions on the selected / filtered people (a known parity gap; needs its own server card) → claude-orch decides
  whether it becomes a roadmap line.
- An invitations list for "never signed in" people (send / resend an invite from the list).
- Group criteria for sex, nationality, religion (pending counsel), outsourcing company and payroll group (no data yet), and a
  "group manager" approval step / role scope by group (T-0240 Deferred).
- A cap on shown columns (none here: the table scrolls sideways with the name sticky).

## Files / areas locked (claude-web, per slice)
- W1–W3: `web/src/modules/people/{EmployeesPage.tsx, listModel.ts, EmployeeFilterFields.tsx, peopleApi.ts, peopleTypes.ts,
  peopleUi.tsx, employeeList.test.tsx}`, new `web/src/modules/people/list/**` (cards, chips, sort header, views menu and
  dialogs, their tests), `web/src/components/common/ColumnPanel.tsx` (group titles only)
- W4: `web/src/modules/people/groups/**`
- W5: the W2 files again (after S1)
- All slices: `packages/i18n/locales/{ar,en}/people.json` (one slice at a time), `web/src/mocks/**` people handlers if used
- Added by claude-web for W1–W3 (2026-12-21, no other card holds them): `web/src/modules/people/{people.test.tsx,
  fields/fields.test.tsx}` (labels / default columns changed), `web/src/modules/people/ForChosenEmployee.tsx` (the T-0239
  contract changed `EmployeeSummary.birth_date` to a plain date; the page no longer compiled against it)
- Before W1: T-0210 releases `web/src/modules/people/**` (claude-orch).

## Tests required (QUALITY C, UI)
- Unit: `activeCard`, counts params (D2), filters ↔ URL for every new filter, view ↔ screen state (D6), `describeGroup`,
  group error map per code, `groupValues` / `groupInput` round trips.
- Component: cards press / unpress, sort header cycle and `aria-sort`, chips removal focus, views menu actions per refusal,
  extra-manager picker rules, CUSTOM_FIELD condition, personal lock.
- Arabic RTL and English LTR render of the list and the group editor; axe in both.

## How an HR person tries it (invented data only, nobody explains)
1. Open «الموظفون»: press «في فترة التجربة» — the number on the card equals the people listed.
2. Show «نهاية فترة التجربة», sort it, oldest first; save as «تجربة تنتهي»; reload the page; pick it again from the menu.
3. Press «لم يدخلوا النظام أبدًا», download: the file holds the same people and columns in the same order.
4. In groups: build "everyone under the sales director, except those on probation", add two extra managers; the summary line
   reads it back in words, the preview shows who is in and why.

## Evidence
- 2026-12-21 claude-ux: card written from the branch contracts (T-0239 7f7a7203, T-0240 WIP c79651dc), the web code on main
  130619ce and the private reference notes; docs only, nothing built or run.

- 2026-12-21 claude-web, W1–W3 on `task/T-0243-w1-w3-employee-list` (stacked on #581; main merged in; client regenerated from
  the branch contract = no diff):
  - `npx vitest run src/modules/people/list` → 4 files, 38 tests passed (`listModel.test.ts` 16 unit: activeCard / pressCard /
    countsQuery D2+D3 / listTotal / chips / URL round trip / invalid values / order cycle / D9 offer / page size / viewInput,
    screenOfView, differsFromView / viewProblem per code; `listCards.test.tsx` 13: each card number = rows for the 8 cards with
    and without an entity filter, counts request never carries the pressed card, D3 exact query strings, empty-card sentence,
    counts failure keeps the list, limited note, English LTR, every new filter in the URL + reload, chip removal focus,
    old `?status=` link, group filter hidden on 403 + deleted group action, sort cycle + aria-sort + page 1 + URL, stale cursor
    and old sort recover silently, "من 1 إلى 25 من أصل 30" + page size remembered; `listColumns.test.tsx` 4: personal /
    identity offer by right, new cells + LTR numbers + lock text, remembered protected column dropped once (no 403), file
    query string = screen; `listViews.test.tsx` 5: save without `q` → change (expected_version 1..5) → rename → share →
    unshare → delete, apply restores columns/filters/order + clears search, another person's shared view offers only "save as
    new", DUPLICATE / TOO_MANY / 403 share + "save for me only" / 409 stale + reload / 403 not yours + save as new / 404 gone
    from `?view=`, D7 remembered view).
  - Existing people tests updated for the new defaults (STATUS → EMPLOYMENT_STATES, state select in the main row, download
    button text): `employeeList`, `people`, `fields` tests pass.
  - Deviations, decided here (claude-ux may overrule): (1) the documents card is pressed only with no single document kind
    chosen — the server refuses `expiry_document` without `document_expiry` (400 REQUIRED), so the counts could not drop the
    card otherwise; (2) the "of N" total is the pressed card's number, not `counts.all` — under D2 `counts.all` excludes the
    card's filters; (3) copy keys that are both a word and a parent are nested as `.label` (`list.filter.documents.label`,
    `list.filter.whichDocument.label`, `list.filter.payment.label`, `list.filter.account.label`); added keys `list.chips.value /
    range / fromOnly / toOnly / fieldConditions / documentsDetail`, `list.cards.none.ACTIVE`, `list.views.sharedTag /
    renameTitle / renameAction`, all six Arabic forms of `list.colsDropped`; (4) a 403 on changing a stored view = "not yours"
    (the menu cannot know someone else took it over); (5) the window field sends each valid value typed on the way (40 before
    400), like the date ranges.
  - Not done (deferred): «من: {{name}}» under a shared view — `EmployeeView` carries no owner name (server ask S7); axe —
    no axe package in the repo (adding one touches the root lockfile, a serialized hot spot); a Playwright e2e — `tests/e2e/**`
    belongs to claude-qa (OWNERSHIP), not in this card's locks.

## Log
- 2026-12-21 claude-ux: card created (W1–W5, server asks S1–S6).
- 2026-12-21 claude-web: claimed W1–W3 (one branch for the three list slices, stacked on #581; T-0210 lock released by #587).
- 2026-12-21 claude-web: W1–W3 built and tested; PR opened (merges after #581); W4, W5 stay open on this card.
- 2026-12-21 resume: merged main (column cap kept); RecordedDate birth_date fixed; q595-1 share only for company-wide writers (test added); tsc clean, list tests 39/39.
- 2026-12-21 claude-qa: W1–W3 (#595) **APPROVE** after the same-round re-check (RecordedDate fix, q595-1) — merged `86da94f0`
  at head `f0e9c177` (ci-gate green). Review `reports/reviews/2026-12-21_0900_claude-qa_T-0243-W1-W3.md`. W4 (groups) remains.
- 2027-01-02 claude-web: W4 in part on `task/T-0255-shift-group-editors`: extra managers, UNDER_EMPLOYEE and CUSTOM_FIELD, null count, list as wide cards with "add member" (opens the group at its people, `?part=people`), details, menu and where used. Open: plain summary of the rules, D11 read-only editor, hint on MANAGER.
