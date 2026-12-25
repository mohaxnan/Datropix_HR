# T-0242 — Employee self check-in / check-out: location policies, geofence, device binding

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · attendance (reference parity; source: the private reference notes, see PRIVATE-REPO.md) |
| Deliverable | Build-ready card: the employee records his own check-in / check-out (web now, phone app in Phase 5), checked against the company's location policy, a geofence per work location, and an optional one-phone binding |
| Role | card by claude-ux; builders claude-backend (S1–S4), claude-web (W1–W3), claude-mobile (M1, Phase 5) |
| Owner | claude-ux (card); each slice is claimed by its builder |
| Status | ACTIVE — S1 #607, S4 #632, S2 #636, S3 #639, W1 #617, W2 #648 merged; W3 + W1 leftovers in review (claude-web, branch task/T-0242-w3-hr) |
| Priority | P1 (parity gap map 2026-12-20, item 4) |
| Depends on | T-0237 slice 1 (migration 0066 `time_policies`, merged), T-0200 (`work_locations`, 0046 / 0067, merged), T-0236 (approval chains, request types), T-0172 (employee groups, 0068 — only for S2 group targets), **T-0245 (session client kind) before S2 and S3** |
| Reviewer | claude-qa (each slice); claude-security (S1 + S3: location data, device keys); claude-db signs every migration |
| Branch | card: `docs/T-0242-self-punch-card`; slices: `task/T-0242-s<N>-<slug>` |
| Rows closed | A10 (punch by phone with location), A7 in part (place of a shift, S2) — `phases/ROADMAP_CORE_HR.md`, attendance line 4 |
| Created / Started | 2026-12-21 / 2026-12-21 |

Sources (read before building): the private gap map of 2026-12-20 (item 4), the private live notes on attendance (punch
sources and location policies, with the 2026-12-20 correction to **five** policies), the private answers D1–D7 and the
device-binding notes (private: Datropix_HR-private/ai-workspace/knowledge/jisr/, see PRIVATE-REPO.md). Nothing below copies
the reference's screens or wording: it describes OUR behaviour.

## Goal (one line)
An employee taps "check in" where he works; the system knows from the company's rules whether this place, this device and
this channel are allowed, stores the smallest proof needed, and HR sees at a glance which punches were outside the fence.

## What we have today (main 9a99a689)
- `time_punches` (0019): employee, instant, IN / OUT, source `MANUAL | IMPORT` only, append-only, unique per employee +
  instant + direction. HR enters by hand or imports the device file (`time.punch.manage`). No self-punch, no location.
- `work_locations` (0046, 0067): names, city, status, manager, version. **No coordinates, no radius.**
- `time_policies` + `time_policy_targets` (0066, T-0237): named, ordered policies per kind (OVERTIME, EXCUSE,
  PUNCH_CORRECTION); first by position wins; applies to all, to org units (with sub-units) or to employees; a kind with no
  rows writes a "Default" row on first read. Rights: `time.shift.manage` writes, `time.attendance.read` reads.
- `time_shift_assignments` (0019 / 0033): pattern per employee per day, drafted then published. **No place on it.**
- Approvals engine (0016 + T-0236): built-in request types per module, chains set by the company (no fixed approver).
- Employee self area `/v1/me/*` (schedule, attendance month, payslips, violations); web `modules/me`, `modules/time`.
- `mobile/` is a placeholder (Phase 5, claude-mobile).

## What the reference does (our own words)
1. Self-punch is a phone-app feature; no web punch was found anywhere (absence seen + help centre).
2. A work location gets a geofence: a point picked on a map (or "my current position") and a radius in metres.
   Min / max radius: unknown.
3. Five location policies, each with assigned employees; one is the default for new hires; HR can override per employee:
   - **by the shift schedule** — the place of the day's shift;
   - **any company location** — inside any fenced location;
   - **anywhere** — accepted from any place, but a punch outside every fence is marked "outside the fence";
   - **blocked** — no phone punch at all (other sources still work);
   - **a custom group of locations** — a named list; optionally one list for check-in and another for check-out.
   In the restricted policies a punch outside the allowed fence is refused.
4. Device binding (company switch): one phone per employee; the first phone used after the switch is bound by itself
   (also a phone already signed in); a phone bound to someone else is refused with "linked to another account" (no name);
   a new phone needs a binding request that goes through the company's approval chain for that request type; on approval
   the new phone is bound and the old one may be released. Two blocking levels: block only punches from an unbound phone,
   or block the whole app on it.
5. Each punch shows source, direction, the phone's operating system, the place and a map link.
6. Unknown: selfie / photo (none seen), offline punches, radius limits, the binding request form fields.

## Our design — every option and its effect

### 1. Channels
| Channel (`time_punches.source`) | Who | Today | After this card |
|---|---|---|---|
| `MANUAL` | HR | yes | unchanged |
| `IMPORT` | HR file | yes | unchanged |
| `SELF_WEB` | employee, browser | no | S2 + W2, only where his policy allows the web channel |
| `SELF_MOBILE` | employee, phone app | no | S2 shapes the server, but **refuses every MOBILE punch** (`CHANNEL_NOT_ALLOWED`) until app sessions exist (T-0245 kind `MOBILE_APP` + M1, Phase 5) |
| `DEVICE`, `API` | punch machines, Open API | no | out of scope (roadmap line A9; device model question #191) |

- Company switch `time.self_punch.enabled` (default **off**): off = every self-punch is refused `SELF_PUNCH_OFF`; nothing
  changes for a company on upgrade.
- Channels are chosen **per location policy** (`channels: ["MOBILE"] | ["WEB"] | ["MOBILE","WEB"]`), not company-wide: office
  staff may punch from the browser while field staff must use the phone. **Default of a new policy: `["MOBILE"]`**
  (the reference's behaviour). Until the phone app exists (Phase 5) a company that wants self-punch adds WEB on purpose.
- Why web is allowed at all: the phone app is Phase 5; the pilot can only try self-punch in the browser. A browser cannot be
  bound to a person (see §5), so the web channel is weaker; the policy screen says so next to the box.
- **The channel is the server's, never the client's (security F1).** It comes from the session's client kind (T-0245:
  `WEB` / `MOBILE_APP`, written at sign-in from the OIDC client the user signed in through): `WEB` session → `SELF_WEB`,
  `MOBILE_APP` session → `SELF_MOBILE`. The body field `channel` stays only as a check: if it differs from the session's
  kind the punch is refused `CHANNEL_NOT_ALLOWED`. A browser that sends `channel: "MOBILE"` and an invented `X-Device-Key`
  therefore gets nothing: no MOBILE-only policy pass, no first bind.
- **No punch is "verified" (security F4).** Position, accuracy and `mocked` are the device's claims; browser tools or any
  HTTP client can send any point. The fence check stops casual misuse, not a determined one. No screen, chip, export or
  copy calls a punch or a place "verified" / «موثّق»; real proof needs app attestation (Owner O4).

### 2. The five location policies (`time_policies.kind = 'PUNCH_LOCATION'`)
One more kind in the T-0237 engine: named, ordered, first by position wins, targets = all / org units / employees, and
(S2, when T-0172 offers it) employee groups. `rules` JSON (shape checked in Rust):

```
{ "mode": "SCHEDULE" | "ANY_COMPANY_LOCATION" | "ANYWHERE" | "BLOCKED" | "LOCATION_GROUP",
  "channels": ["MOBILE", "WEB"],          // at least one unless mode = BLOCKED (then ignored)
  "location_group_id": "<uuid>",          // only and always with LOCATION_GROUP
  "keep_outside_position": true }         // added by S2; absent = true (see §4)
```
- `keep_outside_position` (S2 adds it to the Rust shape check; S1 rows without it read as `true`): `false` = a punch that is
  not inside a fence keeps **no coordinates** (verdict, flags, distance and nearest place are still kept). For a company that
  runs `ANYWHERE` with few fences and will not review positions (PDPL note §4: otherwise a twice-a-day location history).

| Mode | A punch is accepted when | Outside the allowed fence | Needs |
|---|---|---|---|
| `SCHEDULE` | inside the fence of the place of today's published shift assignment; no place on the assignment → the employee's `work_location_id`; neither → refused `NO_PLACE_TODAY` | refused `OUTSIDE_FENCE` | S2 column `time_shift_assignments.work_location_id` |
| `ANY_COMPANY_LOCATION` | inside the fence of any ACTIVE fenced location of the company | refused `OUTSIDE_FENCE` | ≥ 1 fenced location, else refused `NO_FENCED_LOCATION` |
| `ANYWHERE` | always (position still required) | accepted, flag `OUTSIDE_FENCE`, nearest location + distance kept | — |
| `BLOCKED` | never: refused `SELF_PUNCH_BLOCKED` | — | — |
| `LOCATION_GROUP` | inside a fence of the group's check-in list (IN) or check-out list (OUT); one list for both when `separate_in_out = false` | refused `OUTSIDE_FENCE` | a location group (S1 tables) |

- **Default policy.** The first read of the kind writes "Default" at the bottom position with mode **`BLOCKED`** (today's
  behaviour: nobody self-punches). HR changes its mode to make it the rule for everybody else, including new hires: the
  policy that applies to all and sits last IS the new-hire default (no second setting).
- **Per-employee override.** One row per employee (`time_punch_policy_overrides`) naming a policy; it wins over the order.
  Set from the employee's attendance tab; removing it returns him to the ordered list. Audited.
- **Exempt employees.** `time_employee_rules.punch_exempt` (0033) stays as is: an exempt employee may still punch if his
  policy allows; exemption only changes how the day is computed.
- Effect on the day: a self-punch is a punch like any other. Lateness, early leave, the month sheet and payroll read it
  exactly as they read `MANUAL` today. A refused punch stores nothing on `time_punches` (it is counted in metrics only).

### 3. Geofence and position checks
- Per work location (S1): `latitude`, `longitude` (WGS84, `numeric(9,6)`), `fence_radius_m` (integer **50–5000**, default
  **150**), all three set or none. Archived locations never match. Editing a fence affects new punches only.
- Distance: great-circle distance from the reported point to the fence centre with the **`geo`** crate
  (`geo::{Point, Distance, Haversine}`; MIT / Apache-2.0, georust; small utility crate, listed in the slice report). No
  hand-written trigonometry.
- Inside = `distance_m <= fence_radius_m`. The reported accuracy is a separate gate, not added to the radius:
  - Company setting `time.self_punch.max_accuracy_m` (20–500, default **100**). Worse accuracy → refused `LOW_ACCURACY`
    ("move to an open place and try again") in the restricted modes; accepted with flag `LOW_ACCURACY` in `ANYWHERE`.
  - No position at all (permission denied, browser without geolocation) → refused `POSITION_REQUIRED` in every mode except
    `BLOCKED` (already refused). We never accept a self-punch without a position: the policy is the whole point.
- Mocked position: the phone reports it (Android `mocked` in expo-location) → restricted modes refuse `MOCKED_POSITION`;
  `ANYWHERE` accepts with flag `MOCKED_POSITION`. iOS gives no reliable signal through expo-location: unknown, not claimed.
  The browser gives none. `mocked: false` is a claim, not proof (§1, F4).
- **The instant is the server's.** `punched_at` = DB `now()` when the server receives the request, never a client value;
  the client's `captured_at` is used only to refuse a stale position (older than **120 s**, or more than **30 s in the
  future** → `STALE_POSITION`) and is **not stored**. No offline punches in this card (reference: unknown); an offline queue
  is an IDEAS.md entry, not a hidden behaviour.
- Input bounds, checked before any DB call: latitude −90..90, longitude −180..180, finite numbers only (no NaN / ∞),
  `accuracy_m` > 0 and ≤ 10 000; else 422 `INVALID_POSITION` with a fixed message (never the values).
- Double tap (security F3): header `Idempotency-Key` (uuid) is **required**; it is stored on the punch with a unique index
  **`(tenant_id, employee_id, idempotency_key)`** — scoped to the employee, never per tenant, so one employee can never get
  another's answer. Same key + same body → the first answer again; same key + a different body → 422
  `IDEMPOTENCY_KEY_REUSED`; the same key from another employee is simply another key. Plus the existing unique
  (employee, instant, direction).
- Direction: the server proposes the next one (`IN` when the last punch of the work day is `OUT` or none); the employee may
  choose the other one (a forgotten check-out). The button text names the direction.

### 4. What is stored per punch, and who sees it (PDPL: minimum data)
| Data | Where | Kept | Who sees it |
|---|---|---|---|
| source, direction, instant | `time_punches` (existing) | as attendance records today | as today |
| matched location id (inside a fence) | `time_punches.work_location_id` | same as the punch | employee (own), manager (team scope), HR (`time.attendance.read`) |
| verdict `INSIDE` / `OUTSIDE` / `NOT_CHECKED` (manual + import), distance to the matched / nearest fence in metres, accuracy in metres, flags (`OUTSIDE_FENCE`, `LOW_ACCURACY`, `MOCKED_POSITION`) | `time_punches` new columns | same as the punch | same as above |
| device id (when binding is on) | `time_punches.device_id` → `time_devices` | same as the punch | HR with `time.device.manage`; employee (own) |
| **raw coordinates** | separate table `time_punch_positions` (punch id, lat, lng rounded to **4 decimals ≈ 11 m** before insert — PDPL note §4; the accuracy gate makes 1 m false precision; `purge_after`) | **only for punches NOT inside a fence** (`OUTSIDE` or `LOW_ACCURACY` or `MOCKED`) **and** only when the policy's `keep_outside_position` is true; `purge_after` = punch date + company setting **`time.punch.position.retention_days`** (30–180, default **180**; a company may keep less, never more); deleted by the S4 job unless a legal hold covers it | employee (own); HR with the new right **`time.punch.position.read`** **and** data scope on the employee (not in the manager role by default); every read audited |

- A punch inside a fence keeps **no coordinates**: the location id is the proof. That is the minimisation choice.
- Coordinates never enter `audit_events`, logs, traces, error reports, metrics labels, 4xx bodies, notifications, exports or
  e-mails; refused punches (which store nothing) do not log them either. The audit event of a self-punch carries ids,
  verdict and flags only. Only two answers ever carry `latitude` / `longitude`: the position endpoint (S2) and
  `punch-status.allowed_locations` (company fences).
- **Legal basis (PDPL note §2, claude-research 2026-12-21; non-legal reading, Counsel C1–C3 open):** verdict, matched
  location, distance, nearest place, flags, device id = **contract** (L 6(2)); raw coordinates of a non-inside punch =
  **legitimate interest** (L 6(4) + IR 16: verify an exceptional punch, prevent attendance fraud). **Not consent**: it
  would have to be withdrawable, and attendance proof cannot stop on withdrawal.
- **Privacy notice = a notice acknowledgement, not consent (PDPL C-1).** The first self-punch shows the notice; tapping
  «اطلعت» stores a row in `privacy_notice_acks` (S4): employee, notice key `time.self_punch`, text version, channel,
  shown at, acknowledged at. It is **not** written to the consent ledger and has **no withdraw action** anywhere (spec ux/04
  §2 "withdraw" means "this use stops", which we cannot honour). A **new text version** (e.g. the company lowers retention
  or changes its privacy contact) makes the notice show again before the next punch.
- **Notice contents (PDPL C-2, IR 4(1) + L 13)**, values filled from settings and the data map, never hard-coded:
  (a) the company's name and privacy contact (`privacy.contact`), (b) the DPO contact if set (`privacy.dpo_contact`,
  line hidden when empty), (c) purpose and legal basis, (d) retention = the company's `retention_days` value (and "none
  kept" when `keep_outside_position` is false), (e) his rights (access, copy, correction, destruction) and where to ask
  (privacy contact / own requests), (g) the position is **mandatory for a self-punch**; if he refuses he cannot
  self-punch and HR records his attendance by the other channels, recipients (HR of his company only) and that the data
  stays in the Kingdom, and how it is protected. No "how to withdraw consent" line (not consent). Arabic copy: §4a.
- The company's employee privacy policy template gains one line generated from the data-map rows below (L 12).
- **Data map rows (spec ux/04 §3), seeded in S4:**
  | Entity.field | Class | Purpose | Basis | Retention | Action |
  |---|---|---|---|---|---|
  | `time_punch_positions.latitude/longitude` | PII | verify an exceptional punch, prevent attendance fraud | legitimate interest | `retention_days` (30–180, default 180) | DELETE (legal hold skips) |
  | `time_punches.location_verdict / work_location_id / distance_m / flags` (incl. nearest place on an outside punch) | PII | attendance record at the place of work | contract | as attendance records | as attendance records |
  | `time_punches.device_id`, `time_devices.label / platform / last_seen_on` | PII | one phone per employee for punches | contract | as attendance records / while bound | as attendance records |
  | `time_devices.key_hash` | SECURITY | device binding | contract | while the device row exists | — |
  | `privacy_notice_acks.*` | PII | proof the IR 4 notice was given | legal obligation | as attendance records | as attendance records |
- **Legal hold (PDPL note §5, L 18(2)(b)).** Positions tied to a case are kept until it ends: a per-employee hold, placed by
  hand in the privacy center or **from the discipline record** (a `discipline_violations` row or an employee objection /
  grievance `discipline_objections` row about that punch's day), plus an automatic hold while an open punch correction
  (`time_corrections`) or an open violation exists for that employee and day. Built in S4.
- DSR export of an employee includes his punches with verdicts and any coordinates still kept (his own only).
- Company locations' coordinates are company data, not personal data; the employee may see the fences he is allowed to use.

### 4a. Notice copy (Arabic first; claude-ux; `{…}` from settings)
| Key | Arabic | English |
|---|---|---|
| me.punch.notice.title | قبل أول تسجيل حضور: كيف نستخدم موقعك | Before your first check-in: how we use your location |
| me.punch.notice.what | نقرأ موقعك مرة واحدة فقط لحظة ضغطك على «تسجيل الحضور» أو «تسجيل الانصراف». ما نتابع موقعك في الخلفية أبداً. | We read your location once, only when you tap "Check in" or "Check out". We never track it in the background. |
| me.punch.notice.why | الغرض: التحقق من حضورك في مكان العمل تنفيذاً لعقد العمل. وإذا كان التسجيل خارج نطاق مواقع العمل نحتفظ بالإحداثيات للتحقق منه ومنع التلاعب (مصلحة مشروعة لصاحب العمل). | Purpose: checking your attendance at the place of work under your employment contract. If a punch is outside the work locations, we keep its coordinates to check it and prevent misuse (the employer's legitimate interest). |
| me.punch.notice.kept | داخل نطاق الموقع: نحفظ اسم الموقع فقط بدون إحداثيات. خارج النطاق: نحفظ الإحداثيات (بدقة تقارب ١١ متر) لمدة {days, plural, few {# أيام} many {# يوماً} other {# يوم}} ثم تُحذف، إلا إذا ارتبطت بقضية أو تظلّم مفتوح. | Inside a location: we keep only the location name, no coordinates. Outside: we keep the coordinates (to about 11 m) for {days, plural, one {# day} other {# days}}, then delete them, unless they are tied to an open case or grievance. |
| me.punch.notice.kept_none | خارج النطاق: نحفظ أنه خارج النطاق والمسافة لأقرب موقع فقط، بدون إحداثيات. | Outside: we keep only that it was outside and the distance to the nearest location, no coordinates. |
| me.punch.notice.who | يطّلع عليها موظفو الموارد البشرية المخوّلون في {company} فقط، وتُحفظ داخل المملكة، ومحميّة بصلاحية خاصة وسجل لكل اطّلاع. | Only authorised HR staff of {company} can see them; they are stored in Saudi Arabia, protected by a dedicated permission and a log of every view. |
| me.punch.notice.required | الموقع شرط لتسجيل الحضور بنفسك. إذا ما سمحت بقراءته ما تقدر تسجّل من هنا، وتسجّل الموارد البشرية حضورك بالطرق الأخرى. | Your location is required to check in yourself. If you don't allow it you can't punch here, and HR records your attendance in the other ways. |
| me.punch.notice.rights | لك حق الاطلاع على بياناتك ونسخة منها وتصحيحها وطلب إتلافها. للتواصل: {privacy_contact}{dpo_line} | You may see your data, get a copy, correct it and ask for its destruction. Contact: {privacy_contact}{dpo_line} |
| me.punch.notice.ack | اطلعت | I have read this |
Button says «اطلعت», never «أوافق». No "cancel consent" anywhere. Closing the dialog without «اطلعت» = no punch, no
geolocation prompt.

### 5. Device binding (phone channel only)
- Company setting `time.device_binding.mode`: `OFF` (default) · `BLOCK_PUNCH` · `BLOCK_APP`.
  - `BLOCK_PUNCH`: from an unbound phone the employee can read his data and send requests; a punch is refused
    `DEVICE_NOT_BOUND`.
  - `BLOCK_APP`: an unbound phone gets only the binding-request screen; **every authenticated route** an app session calls
    (`/v1/me/*`, inbox, tasks, approvals, everything) is refused `DEVICE_NOT_BOUND`, except an explicit allow-list: own
    devices (`GET /v1/me/devices`), binding request create / withdraw, sign-out. A new route is blocked by default.
  - **Both modes key on the session's client kind (security F2), not on the header.** A `MOBILE_APP` session (T-0245) with
    no, malformed or unbound `X-Device-Key` is `DEVICE_NOT_BOUND`; dropping the header does not turn an app into "web".
  - `WEB` sessions are not phones: binding does not touch them (login + MFA protect it). With binding on, **a web punch is
    still decided by the policy channels**; the policy screen warns "the web channel is not bound to a device".
- Device identity: on first start the app creates a random 32-byte key (`expo-crypto` `getRandomBytes`) kept in the
  Keychain / Keystore (`expo-secure-store`) and sends it in header `X-Device-Key` (base64url, exactly 32 bytes, else 400)
  over TLS. The server stores only **SHA-256 of the key** (`sha2` crate) + platform (`IOS` / `ANDROID`) + a label from
  `expo-device` (e.g. "iPhone 15"). The key and its hash never appear in logs, audit, approval payloads or API answers.
  No IMEI, serial, advertising id or phone number. Limit stated: a rooted phone can copy its own key; binding stops
  lending a phone, not a determined attacker.
- First bind: when the mode becomes non-`OFF`, the first request of a **`MOBILE_APP` session** of an employee with no ACTIVE
  device binds that key (a phone already signed in is bound on its next request; nobody is signed out). A `WEB` session
  never binds anything. One ACTIVE device per employee and one ACTIVE `key_hash` per tenant (partial unique indexes); two
  parallel first binds with different keys end with exactly one ACTIVE.
- A key already bound to another employee of the same company → refused `DEVICE_BOUND_TO_OTHER`; the body has no name,
  employee id or device id. Key lookup only inside the caller's tenant under RLS; no API takes a key / hash / device id and
  returns its owner. The same phone used for two companies is two separate tenants: no cross-tenant lookup.
- New phone → `POST /v1/me/devices/binding-requests` creates an approval request of the built-in type
  **`time.device_binding`** (module `time`). **Who approves is the company's chain for that type** (T-0236 designer: manager,
  unit head, location manager, a role, a group manager, a named person…); no approver is assumed in code. The type starts
  enabled with the engine's default chain and HR edits it like any other type.
  The hash comes from the request's own `X-Device-Key`, never from the body; refused at creation when that key is ACTIVE
  for someone else. The requester never decides his own request (engine rule), even when he is his own manager.
- On approval (re-checked under a row lock: key bound elsewhere meanwhile → the request fails closed, nothing changes): the
  new key becomes ACTIVE; the old one becomes `REPLACED` (one phone per employee — always; no "keep both").
  On rejection / withdrawal: nothing changes. One open request per employee (409 `REQUEST_OPEN`).
- HR (`time.device.manage` **and** data scope on the employee — out of scope → 404; new right, HR admin role by default) sees
  an employee's devices (label, platform, bound since, last seen date — date only) and can **release** one (status `RELEASED`, reason required, audited); the next app request
  of that employee then binds by itself (first-bind rule).
- `last_seen_on` is a DATE updated at most once a day: no movement history is built from device rows.

### 6. Rights
| Right | New? | Default roles | Allows |
|---|---|---|---|
| `time.punch.self` | new | employee | `POST /v1/me/punches`, `GET /v1/me/punch-status` |
| `time.shift.manage` | existing | HR admin | location policies, location groups, overrides, the `time.self_punch.*` and `time.punch.position.retention_days` settings (a generic settings writer without it → 403; changes audited) |
| right that edits work locations today (T-0200) | existing | HR admin | fences (HR-level only, not a location manager's scoped right — hardening S1-6) |
| `time.punch.position.read` | new | HR admin only | raw coordinates of a punch, **plus** data scope on the employee; every read audited |
| `time.device.manage` | new | HR admin | devices list, release (plus data scope), `time.device_binding.mode` (writable only with this right) |
| existing company-settings right | existing | HR admin | `privacy.contact`, `privacy.dpo_contact` (S4) |
| privacy-center hold right (spec ux/04 §4; S4 names it `privacy.hold.manage`, new) | new | HR admin | place / lift a legal hold |
Permission matrix test rows for every operation (QUALITY C).

## Slices (one PR each; migration numbers given by claude-orch, main ends at 0069)
**Build order: S1 → S4 → S2 → S3** (S4 now carries the privacy parts S2 needs: notice acks, retention setting, holds).
S2 and S3 also need **T-0245** (session client kind) merged first. W1 after S1; W2 after S2; W3 after S2 (+ S3 for devices).

### S1 — server: fences, punch fields, location groups, policy kind (claude-backend; claude-db signs)
Migration A (expand only, works with the code before it):
- `work_locations` + `latitude numeric(9,6)`, `longitude numeric(9,6)`, `fence_radius_m integer` (all nullable, CHECK all
  or none, lat −90..90, lng −180..180, radius **50..5000** — reference max confirmed 5000 m by claude-jisr, claude-orch
  2026-12-21; default 150), column UPDATE grant only.
- `time_punches.source` CHECK widened to `MANUAL | IMPORT | SELF_WEB | SELF_MOBILE`; new nullable columns
  `work_location_id` (composite FK), `location_verdict` (`INSIDE | OUTSIDE | NOT_CHECKED`, NULL = old rows read as
  NOT_CHECKED), `distance_m integer ≥ 0`, `accuracy_m integer ≥ 0`, `flags text[]` (CHECK subset of the three flags),
  `device_id uuid` (FK added in S3). INSERT grant on the new columns.
- `time_punch_positions` (tenant, punch_id FK ON DELETE CASCADE, latitude / longitude `numeric(8,5)`, `purge_after date`);
  RLS ENABLE + FORCE, `tenant_isolation`, SELECT / INSERT / DELETE grants (no UPDATE).
  Pointer: values are rounded to **4 decimals (≈ 11 m)** before insert (PDPL note §4; claude-backend already told).
- `time_punch_location_groups` (name_ar, name_en unique per company, `separate_in_out boolean`, version) and
  `time_punch_location_group_items` (group FK CASCADE, work_location FK, `side IN | OUT | BOTH`; BOTH only when not
  separate; unique per group + location + side).
- `time_policies.kind` CHECK widened with `PUNCH_LOCATION`; `time_policies.is_default boolean` (only PUNCH_LOCATION,
  exactly one per company: partial unique index; marking one clears the others; the default cannot be unmarked or
  deleted, mark another one instead). Resolution: employee's own policy › first covering policy by position › the
  default policy › built-in BLOCKED. The first read seeds a BLOCKED policy that is the default (upgrade changes nothing).
  (Reference fact confirmed by claude-jisr, claude-orch 2026-12-21.)
- `time_punch_policy_overrides` (employee unique, policy FK, set_by membership, version).
- Registries: isolation suite (4 new tables + FK probes), db `TENANT_TABLES`, restore-drill seed, `migrations/AREA.md`.

Code: `attendance::punch_location` (rules shape, resolution with override, fence match with `geo`), policy kind in
`policies`, location-group CRUD, fence PUT on work locations.
Endpoints (OpenAPI + generated client):
- `PUT /v1/people/work-locations/{id}/fence` `{latitude, longitude, radius_m, expected_version}` · `DELETE …/fence`
- `GET|POST /v1/time/punch-location-groups` · `GET|PUT|DELETE /v1/time/punch-location-groups/{id}` (409 `IN_USE` when a
  policy names it)
- `/v1/time/policies?kind=PUNCH_LOCATION` (existing endpoints, new kind)
- `PUT|DELETE /v1/time/employees/{employee_id}/punch-policy` `{policy_id, expected_version}`
- `GET /v1/time/employees/{employee_id}/punch-policy/effective` → `{policy, source: OVERRIDE | ORDER, mode, channels, locations[]}`

Acceptance:
- [ ] Fence: radius 49 and 5001 refused 400; lat without lng refused; archived location never matches.
- [ ] Exactly one default location policy; marking another clears the first; an override beats it.
- [ ] Each of the 5 modes resolves and decides as the table in §2 (table-driven test, both channels, IN and OUT, separate
      in/out lists, no place today, no fenced location).
- [ ] Override beats order; removing it restores order; default row is `BLOCKED`; upgrade changes no behaviour.
- [ ] Distance tested against known points (e.g. two points 0.001° apart on a latitude near 24.7° N) with the `geo` crate,
      boundary `== radius` inside.
- [ ] Isolation tests for 4 new tables; permission matrix rows; audit events without coordinates.
- [ ] 0066 policies of other kinds unaffected (existing tests green).

### S2 — server: the self-punch itself + place of a shift (claude-backend; claude-security reviews)
Needs: S1, **S4** (notice acks, retention setting) and **T-0245** (session client kind) on main.
Migration B:
- `time_shift_assignments.work_location_id` (nullable, composite FK) — the place of a shift (row A7, in part); roster write
  accepts it.
- `time_punches.idempotency_key uuid` (nullable for old rows) + unique index **`(tenant_id, employee_id, idempotency_key)`**
  (security F3; never per tenant) + a stored hash of the request body to tell a replay from a reuse.
- Company settings keys `time.self_punch.enabled` (bool, default false), `time.self_punch.max_accuracy_m` (20–500,
  default 100); writable only with `time.shift.manage`, audited.
- Policy rules shape gains optional `keep_outside_position` (bool, absent = true; §2).
- **Decision A2 (claude-orch, 2026-12-23; claude-ux spec `specs/ux/18-self-punch.md` assumption A2):** changing a policy's
  `keep_outside_position` bumps the privacy-notice version for the employees of that policy (the notice text differs), so
  each of them must acknowledge the new version (`PRIVACY_NOTICE_REQUIRED` until then). Test: flip the flag → the next
  punch-status shows `acknowledged: false` with the new version; a punch before the new ack → 422.
Endpoints:
- `GET /v1/me/punch-status` → `{enabled, policy: {name, mode, channels}, session_channel: "WEB" | "MOBILE",
  next_direction, today: [punches with verdict], allowed_locations: [{id, name_ar, name_en, latitude, longitude,
  radius_m}], notice: {acknowledged, version, retention_days, keeps_outside_position, company_name, privacy_contact,
  dpo_contact | null}}` (the W2 notice is built from `notice`, never from hard-coded values).
- `POST /v1/me/punches` headers `Idempotency-Key` (**required** uuid, else 400), `X-Device-Key` (app sessions only); body
  `{direction, channel: "WEB" | "MOBILE", position: {latitude, longitude, accuracy_m, captured_at, mocked?}}`
  with `deny_unknown_fields` (no `employee_id`, `verdict`, `location_id`, `punched_at`; unknown field → 400 with a fixed
  message that echoes no value) →
  201 `{punch: {id, punched_at, direction, verdict, location: {id, name}|null, distance_m, flags[]}}`.
  - Channel = the **session's client kind** (§1, F1); body `channel` ≠ session kind → `CHANNEL_NOT_ALLOWED`; every `MOBILE`
    punch → `CHANNEL_NOT_ALLOWED` while no `MOBILE_APP` session can exist.
  - The punch always lands on the caller's own employee; a member with no employee → refused, no row.
  - Notice not acknowledged in its current version → 422 `PRIVACY_NOTICE_REQUIRED` (no position is read by the server).
  - Refusals 422 with `code` ∈ `SELF_PUNCH_OFF, SELF_PUNCH_BLOCKED, CHANNEL_NOT_ALLOWED, PRIVACY_NOTICE_REQUIRED,
    POSITION_REQUIRED, INVALID_POSITION, LOW_ACCURACY, STALE_POSITION, MOCKED_POSITION, OUTSIDE_FENCE, NO_PLACE_TODAY,
    NO_FENCED_LOCATION, DEVICE_NOT_BOUND, DEVICE_BOUND_TO_OTHER, IDEMPOTENCY_KEY_REUSED` and, for `OUTSIDE_FENCE`,
    `nearest: {name, distance_m}` chosen **only among the locations his policy allows** (never coordinates; H S2-14).
  - Position row written only when not `INSIDE` and the policy's `keep_outside_position` is true; `purge_after` = punch
    date + `time.punch.position.retention_days` (S4 setting).
- `POST /v1/me/privacy-notices/time.self_punch/acknowledgements` `{version, channel}` → writes one `privacy_notice_acks`
  row (S4 table; PDPL C-1). **Not** the consent ledger; no withdraw endpoint exists. A version other than the current one
  → 409 `NOTICE_VERSION_CHANGED` (the client reloads the text).
- Punch lists (`GET /v1/time/punches`, employee day view) gain `source`, `verdict`, `location`, `distance_m`, `flags`
  (never `latitude` / `longitude`);
  `GET /v1/time/punches/{id}/position` → `{latitude, longitude, accuracy_m}` with `time.punch.position.read` **and** data
  scope on the punch's employee; out of scope / other tenant / none kept / purged → one 404 (no oracle); every 200 writes
  audit `time.punch.position.viewed` (actor, punch id, employee id; no coordinates).
- Both POSTs keep CSRF: a cookie session without `X-CSRF-Token` → 403 (no exemption added to `middleware.rs`).
- Rate limit: 6 self-punch attempts per employee per minute (429), keyed on the membership, not the IP (H S2-11; reuse
  `governor` as in `throttle.rs`).
Acceptance (security S2-1..10 and PDPL C-1, C-2, item 3 are blockers):
- [ ] Given policy `ANYWHERE` and a point 3 km from every fence, when he checks in, then 201 with flag `OUTSIDE_FENCE`,
      the nearest allowed location and distance, and one `time_punch_positions` row rounded to 4 decimals with
      `purge_after` = today + the company's `retention_days` (default 180; test with 30 too).
- [ ] Same with `keep_outside_position: false` → 201, verdict and distance kept, **no** position row.
- [ ] Given policy `ANY_COMPANY_LOCATION` and a point inside location X, then 201 `INSIDE` X and **no** position row.
- [ ] Every refusal code has a test; a refused punch writes no row.
- [ ] F1: a `WEB` session sending `channel: "MOBILE"` (with or without an `X-Device-Key`) → `CHANNEL_NOT_ALLOWED`, no row,
      no device bound; every `MOBILE` punch refused while no `MOBILE_APP` session exists; body `employee_id` → 400.
- [ ] F3: `Idempotency-Key` missing / not a uuid → 400; same key twice from the same employee → one row, same answer;
      same key from another employee of the same company → his own new punch (no leak of the first answer); same key +
      different body → 422 `IDEMPOTENCY_KEY_REUSED`.
- [ ] `punched_at` is the DB clock (a client `punched_at` is refused as an unknown field); `captured_at` older than 120 s
      or > 30 s ahead → `STALE_POSITION`; `captured_at` is not stored (DB read test).
- [ ] Input bounds: lat 91, lng −181, `NaN`, `Infinity`, `accuracy_m` 0 and 10 001 → 422 `INVALID_POSITION` before any DB
      call (no 500).
- [ ] **No coordinates in logs** (PDPL item 3, S2-6): a log / trace capture over a 201, every 422 code and a 400 JSON
      rejection finds no latitude / longitude value, no `position` body, nothing in error reports or metric labels.
- [ ] Contract test: no `latitude` property in any answer except the position endpoint and `punch-status.allowed_locations`
      (S2-8); exports, notifications and e-mails carry none.
- [ ] Notice: first punch without an acknowledgement → `PRIVACY_NOTICE_REQUIRED`; acknowledge → stored in
      `privacy_notice_acks`, nothing in the consent ledger, no withdraw route in the contract; a new version (company lowers
      `retention_days`) → `acknowledged: false` again. `notice` values come from settings (test with and without a DPO).
- [ ] `SCHEDULE`: place of the published assignment wins over the employee's work location; draft assignments ignored.
- [ ] Self-punch feeds the day computation, month sheet and payroll exactly like a manual punch (existing compute tests
      re-run with a `SELF_WEB` punch).
- [ ] Position endpoint: manager without the right → 403; HR with the right but out of scope → 404;
      other company → 404 (isolation); every 200 audited without coordinates.
- [ ] CSRF: both POSTs without `X-CSRF-Token` on a cookie session → 403.
- [ ] Settings `time.self_punch.*` with a generic settings writer lacking `time.shift.manage` → 403; change audited.

### S3 — server: device binding (claude-backend; claude-security reviews)
Needs: S2 and **T-0245** (client kind `MOBILE_APP`). Until app sessions exist (M1) S3 is tested with a test-only
`MOBILE_APP` session; nothing reaches users before Phase 5.
Migration C: `time_devices` (employee, `key_hash bytea`, platform, label ≤ 60, status `ACTIVE | REPLACED | RELEASED`,
bound_at, last_seen_on date, released_by, release_reason); **partial unique indexes: one ACTIVE per employee, one ACTIVE
`key_hash` per tenant**; composite FK `time_punches.device_id`; built-in request type `time.device_binding` registered by
the module's `ensure_setup` (no tenant row in the migration). Setting `time.device_binding.mode` (`OFF | BLOCK_PUNCH |
BLOCK_APP`, default OFF), writable only with `time.device.manage`.
Endpoints: `GET /v1/me/devices` · `POST /v1/me/devices/binding-requests` `{label, platform}` + `X-Device-Key` (the hash
comes from this header only) · `DELETE /v1/me/devices/binding-requests/{id}` (withdraw) ·
`GET /v1/time/employees/{id}/devices` · `POST /v1/time/employees/{id}/devices/{device_id}/release` `{reason}` (both with
`time.device.manage` + data scope; out of scope → 404).
**Device gate (security F2):** one layer over **all authenticated routes**, keyed on the session's client kind:
`WEB` → untouched; `MOBILE_APP` → key checked (format, bound, ACTIVE). `BLOCK_PUNCH` refuses only the punch; `BLOCK_APP`
refuses every route except the allow-list (own devices, binding request create / withdraw, sign-out). The allow-list is
the only exemption: a route added later is blocked by default.
Acceptance (security S3-1..7 are blockers):
- [ ] Mode switched on → the first `MOBILE_APP` request binds; second employee with the same key → `DEVICE_BOUND_TO_OTHER`,
      no name, employee id or device id in the body; a `WEB` session never binds.
- [ ] F2: a `MOBILE_APP` session with no / malformed / unbound key → `DEVICE_NOT_BOUND` (header dropped ≠ web).
- [ ] **Router test:** walks every authenticated route of the router with an unbound `MOBILE_APP` session under
      `BLOCK_APP` and expects `DEVICE_NOT_BOUND` for all except the allow-list (a new route fails the test until it is
      blocked or listed on purpose).
- [ ] `BLOCK_PUNCH` vs `BLOCK_APP` matrix test (read, request, punch × bound / unbound × `MOBILE_APP` / `WEB`).
- [ ] Concurrency: two parallel first binds with different keys → exactly one ACTIVE.
- [ ] Binding request runs the company chain (test with two different chains: no approver hard-coded); approve → new
      ACTIVE, old REPLACED; reject → unchanged; second open request → 409; the requester who is his own manager cannot
      decide it; key bound elsewhere between create and approval → fails closed, nothing changes.
- [ ] Key format (32 bytes base64url) else 400; only the hash stored (DB test reads the row); key and hash never in logs,
      audit, approval payloads or answers (log capture test).
- [ ] HR list / release: right + scope, out of scope → 404; release reason required and kept on the released row (frozen
      by the 0080 trigger); the release itself audited, ids only, never the reason text (hardening s639-6); the next app
      request binds again; mode writable only with `time.device.manage`.

### S4 — server: privacy parts — notice acks, retention, legal holds, data map (claude-backend; claude-security reviews)
Built **right after S1, before S2** (security F5: none of these exists in code today; only `files.legal_hold`, 0040).
Migration D:
- `privacy_notice_acks` (tenant, employee FK, `notice_key text`, `text_version text`, channel `WEB | MOBILE`, shown_at,
  acknowledged_at; unique per employee + key + version; INSERT / SELECT only). RLS ENABLE + FORCE, isolation test. This is
  **not** the consent ledger and has no withdraw.
- `privacy_legal_holds` (tenant, employee FK, `source` `MANUAL | DISCIPLINE_VIOLATION | DISCIPLINE_OBJECTION`, source id
  (composite FK by source), reason (required), placed_by, placed_at, until date null, lifted_by, lifted_at, lift_reason).
  RLS ENABLE + FORCE, isolation test. Placing and lifting audited (spec ux/04 §4).
- Settings: `time.punch.position.retention_days` (30–180, default 180; `time.shift.manage`), `privacy.contact` (text),
  `privacy.dpo_contact` (text, optional) (existing company-settings right). Changing `retention_days` or a contact bumps
  the self-punch notice version (§4: shown again).
Code:
- Notice registry: key `time.self_punch`, Arabic / English text of §4a, version = hash of the template + the values it shows.
- Hold actions: `POST|DELETE /v1/privacy/legal-holds` (right `privacy.hold.manage`, new, HR admin), and "keep this
  employee's punch positions" from a discipline violation or an objection (grievance) record: one call with
  `source = DISCIPLINE_VIOLATION | DISCIPLINE_OBJECTION`, lifted with a reason when the case ends.
- Daily job (ADR-0010 queue), **per tenant under that tenant's context with the normal app role (no BYPASSRLS)**: deletes
  `time_punch_positions` with `purge_after < current_date` unless held — held = an active `privacy_legal_holds` row of the
  employee, **or** an open `time_corrections` row, an open `discipline_violations` row or an open objection for that
  employee and that punch's day. If a definer function is used: fixed `search_path`, no row input, EXECUTE only for the
  job role. Every deleted position id goes to the deletion ledger (ADR-0013 A1.8). Audit event with counts only.
  A lowered `retention_days` also shortens rows already kept (next run; H S4-5).
- Data-map seed: the rows of §4 as a seed file the privacy center reads (entity, field, class, purpose, basis, retention,
  action, recipients, stored in KSA); one line of the employee privacy-policy template generated from them.
- DSR export of an employee includes his punches with verdicts and his kept positions, nothing of anyone else.
Acceptance (security S4-1..4 are blockers):
- [ ] Job test: held (manual hold, hold from a violation, hold from an objection, open correction) and not-held rows; only
      the not-held past-`purge_after` rows go; lifting a hold lets the next run delete.
- [ ] Every deleted id is in the deletion ledger; the restore drill replays it: a restored backup does not bring the
      coordinates back.
- [ ] The job runs with the app role, one tenant at a time (test: tenant A's run never touches tenant B's rows).
- [ ] DSR export of employee X has X's positions only (two employees, two tenants).
- [ ] Notice acks: isolation test; no withdraw route; new version after a `retention_days` change.
- [ ] Settings bounds: `retention_days` 29 and 181 refused 400.

### W1 — web: settings for HR (claude-web; claude-ux reviews)
- Settings → Attendance → **Punch places**: tab 1 "Locations" — each work location with fence state (set / not set), radius,
  "set fence": coordinates fields + **"use my current position"** (browser Geolocation API, no package) + radius field
  (metres, 50–5000). Map picker: **not in W1** (tile provider is an Owner question O1); a read-only small map comes after O1.
- Tab 2 "Location policies": the T-0237 policy list with the new kind — mode chosen as five radio cards with one sentence of
  effect each (Arabic copy in the slice brief from claude-ux), channels checkboxes (web box carries the "not bound to a
  device" note; the phone box carries «يعمل بعد إطلاق تطبيق الجوال» until app sessions exist), location-group picker for
  `LOCATION_GROUP`, targets (all / units / employees / groups), order by drag; the last "applies to all" row labelled as the
  rule for new hires. Checkbox **«الاحتفاظ بإحداثيات التسجيل خارج النطاق»** (`keep_outside_position`, on by default) with
  the hint «إذا ألغيته نحفظ أنه خارج النطاق والمسافة فقط، بدون إحداثيات». No word "verified" / «موثّق» anywhere (F4).
- Tab 3 "Location groups": name, "separate check-in and check-out places" switch, two lists or one, add all / remove.
- Tab 4 "Device binding": mode as three radio cards (off / block punches only / block the app), link to the approval chain
  of `time.device_binding` in the request designer (hardening S3-10: warn when that chain auto-approves).
- Company settings `time.self_punch.enabled`, `time.self_punch.max_accuracy_m`, **`time.punch.position.retention_days`**
  (30–180, default 180; hint «تقدر تقلّلها، ما تقدر تزيد عن ١٨٠ يوماً. تغييرها يعرض إشعار الخصوصية على الموظفين من جديد.»)
  in the settings list; `privacy.contact`, `privacy.dpo_contact` in the company privacy settings (they fill the notice).
Acceptance: every option of §2–§5 reachable on screen; RTL; keyboard and screen-reader labels (WCAG 2.2 AA); 409 / 400
codes turned into sentences; MSW mocks + component tests per tab; retention 29 / 181 shown as a field error.

### W2 — web: the employee's punch (claude-web; claude-ux reviews)
- **Copy and flows: [spec ux/18](../../specs/ux/18-self-punch.md)** (claude-ux, 2026-12-22) — W2 punch card, every refusal and
  browser-permission sentence, the notice dialog (§4a refined), and the W1 parts waiting for S2 / S3 / S4
  (`keep_outside_position`, settings, device-binding tab, employee devices) plus backlog u617-1..5. Arabic first.
- Home / "my day": one large button naming the direction ("check in" / "check out"), today's punches with verdict chips,
  the policy name in one line. Hidden when `enabled = false` or `session_channel` is not in the policy's channels (then one
  sentence why). The web sends `channel: "WEB"`; it never offers or sends `MOBILE` (the server decides the channel, F1).
- First use, and again whenever `notice.acknowledged` is false (a new version): the **privacy notice dialog** with every
  line of §4a, filled from `punch-status.notice` (company name, privacy contact, DPO line only when set, the company's
  `retention_days`, the "none kept" line when `keeps_outside_position` is false). One primary button **«اطلعت»** (never
  «أوافق»), plus «ليس الآن». «اطلعت» → `POST …/acknowledgements` → then the punch flow. «ليس الآن» → no punch, no
  geolocation prompt, the button stays with one line «لازم تطّلع على إشعار الخصوصية قبل أول تسجيل». No "withdraw" anywhere.
- **Geolocation only after the button tap** (security W2-2): `navigator.geolocation.getCurrentPosition` with
  `enableHighAccuracy: true`, `timeout: 15000`, `maximumAge: 0`; no `watchPosition`, no prefetch on page load, no reading
  when the page opens. Each refusal code → a sentence with what to do (e.g. permission denied in the browser → how to allow
  it; `PRIVACY_NOTICE_REQUIRED` → reopen the dialog; `IDEMPOTENCY_KEY_REUSED` → "try again").
- **Position only in the POST body** (security W2-1): never in a URL or query string, `localStorage` / `sessionStorage` /
  `IndexedDB`, React Query cache persisted to storage, analytics or an error reporter; the error reporter's breadcrumbs
  drop the request body. A fresh `Idempotency-Key` (uuid) per tap, reused only for an automatic retry of that same tap.
- `OUTSIDE_FENCE` in a restricted mode: shows the nearest allowed place and distance, and a link to a punch correction
  request (existing T-0237 flow) — the employee is never stuck.
- Chips and texts never say "verified location" / «موقع موثّق» (F4): «داخل نطاق {place}» / «خارج النطاق».
Acceptance: Given policy ANYWHERE and no fence nearby, the punch is recorded and the chip says "outside the fence";
Given permission denied, no request is sent and the sentence explains; Given no acknowledgement, the dialog shows all §4a
lines with the company's values and «اطلعت», and no geolocation call happens before it is tapped; Playwright e2e with a
mocked geolocation that also asserts: no `getCurrentPosition` call before the tap, no `watchPosition`, the request URL has
no coordinates, and local / session storage and IndexedDB hold no coordinates after the punch.
W2 acceptance e2e (claude-qa, 2026-12-25): `tests/e2e/specs/self-punch.spec.ts` (PR on branch `tests/T-0242-w2-e2e`).

### W3 — web: HR views (claude-web; claude-ux reviews)
- Daily attendance and the employee day drawer: per punch source, direction, place name or "outside the fence (N m from
  X)", accuracy, flags; filter "outside the fence" and "mocked position". "Show position" button only with
  `time.punch.position.read`, showing coordinates as text + copy button (no external map link until O1); the drawer says
  «كل اطّلاع على الإحداثيات يُسجَّل». Never "verified" (F4).
- Employee file → attendance tab: effective punch policy (override / from order), "change for this employee", devices list
  with release (reason required).
Acceptance: a manager without the right sees verdicts but never the button; counts of outside-fence punches per day.

### M1 — phone app punch (claude-mobile, Phase 5; listed so the server is shaped for it now)
Needs: T-0245 (the app signs in through its own OIDC client → session kind `MOBILE_APP`; until then the server refuses
every MOBILE punch), S2, S3.
Libraries: `expo-location` (foreground permission only, `Accuracy.High`, read `coords.accuracy` and `mocked`),
`expo-secure-store` + `expo-crypto` (device key), `expo-device` (label), `react-native-maps` only after O1. Same screens as
W2 (same notice and «اطلعت») plus the binding-request screen (status: waiting / approved / rejected).
Blockers (security M1-1..3):
- [ ] Foreground permission only: no `ACCESS_BACKGROUND_LOCATION`, no `UIBackgroundModes: location`, no `expo-task-manager`
      location task — a CI check on `app.json` / the built manifest fails the build otherwise. No background location, ever.
- [ ] Device key in `expo-secure-store` with `WHEN_UNLOCKED_THIS_DEVICE_ONLY` and excluded from Android Auto Backup, so a
      backup restored on a new phone does not clone the binding.
- [ ] Key sent only over TLS in `X-Device-Key`; never logged, never in crash reports.
App attestation (Play Integrity / App Attest) waits for Owner O4.

## Files / areas locked (per slice; claim each when it starts)
- S1: `backend/migrations/<A>_punch_places.sql` (new), `backend/migrations/AREA.md`, `backend/crates/attendance/src/{punch_location/**,policies/**,punches.rs,lib.rs}`,
  `backend/crates/people/src/` (fence on work locations only), `backend/bins/api/src/routes/{people_file.rs,time_policies.rs,punch_places.rs (new),routes.rs}`,
  `backend/Cargo.toml` + `backend/crates/attendance/Cargo.toml` (`geo`), registries (`backend/crates/db/tests/common/mod.rs`,
  `tests/isolation/src/registry.rs`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`), `contracts/openapi.yaml`,
  `packages/api-client/src/**` (generated), `backend/crates/access/**` (new rights only).
- S2: `backend/migrations/<B>_self_punch.sql`, `backend/crates/attendance/src/{self_punch.rs (new),policies/** (rules shape: `keep_outside_position`),roster.rs,shifts.rs,compute.rs (read only unless a test needs a fixture)}`,
  `backend/crates/tenancy/src/settings.rs` (2 keys), `backend/bins/api/src/routes/{me_punch.rs (new),routes.rs}`, log-capture test helper, contract + client.
- S3: `backend/migrations/<C>_devices.sql`, `backend/crates/attendance/src/devices/**` (new), `backend/bins/api/src/{middleware.rs (device gate layer over all authenticated routes),routes/me_devices.rs (new),routes.rs}`,
  router-walk test, `backend/Cargo.toml` (`sha2` if not present), settings key, contract + client.
- S4: `backend/migrations/<D>_privacy_notice_holds.sql` (new), `backend/crates/privacy/**` (new crate: notice registry, acks, legal holds, data-map seed) + workspace member in `backend/Cargo.toml`,
  `backend/crates/attendance/src/retention.rs` (new), jobs registration, `backend/crates/tenancy/src/settings.rs` (3 keys), `backend/bins/api/src/routes/{privacy.rs (new),discipline.rs (hold action only),routes.rs}`,
  registries (isolation suite, `TENANT_TABLES`, restore-drill seed), `backend/crates/access/**` (`privacy.hold.manage` only), contract + client.
- W1/W3: `web/src/modules/time/punchPlaces/**` (new), `web/src/modules/people/file/attendance*` , `web/src/modules/settings/{settingsSections,settingsModel}.ts`,
  `web/src/mocks/punchPlacesHandlers.ts` (new), `packages/i18n/locales/{ar,en}/time.json`.
- W2: `web/src/modules/me/punch/**` (new), `web/src/modules/home/**` (one card), `web/src/mocks/mePunchHandlers.ts` (new), i18n `me.json`, `web/e2e/self-punch.spec.ts` (new).
  W2 as built (claude-web, 2026-12-25): the card sits on `web/src/modules/me/MyHomePage.tsx` («صفحتي»), not `home/**`; the
  Playwright spec is NOT in this PR (`tests/**` is claude-qa's; the W2-1/W2-2 checks are component tests in
  `me/punch/punch.test.tsx`; issue `reports/issues/2026-12-25_T-0242-w2-playwright-spec.md`). Extra paths: the contract change
  S2 left for W2 (`contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts`, `backend/crates/attendance/src/{punches.rs,
  roster.rs}` — schema attributes only, committed by claude-backend), the web mocks / tests that build punches and roster
  rows (`web/src/mocks/{timeHandlers,sheetHandlers,scheduleHandlers,mockApiClient}.ts`,
  `web/src/modules/time/{time,schedule,overtimeRequest}.test.tsx`, `web/src/modules/time/sheet/sheetTestKit.tsx`).
- This card file: claude-ux.

## Not in this card (stated, not forgotten)
- Punch machines and the Open API source (roadmap A9, device-model question #191).
- Selfie / face check (none in the reference; would be biometric = sensitive data under PDPL; IDEAS.md if ever).
- Offline punches; background tracking (never); punch reminders (T-0173).
- A map with tiles (Owner O1).
- App attestation / signed punches (Owner O4); hardening items H of the security review (go to T-0116 when the slice merges).

## Decisions (2026-12-23, claude-orch under the Owner's delegation of 2026-12-11)
The recommended answers below are decided; O4 stays open (before M1).
- **O1 = (a) no map.** Coordinates + "use my current position" only; no tile provider, no map picker in W1–W3.
- **O2 = yes, per policy, off by default.** Web punch only where the employee's location policy lists the `WEB` channel and the
  company setting `time.self_punch.enabled` is on (default false).
- **O3 = 180 days, default and maximum.** `time.punch.position.retention_days` 30–180, default 180; inside-fence punches keep no
  position.
- **Radius** 50–5000 m (as built in S1, 0072).
- **Default policy**: one explicit default policy, seeded `BLOCKED` on first read (as built in S1); no punch until HR chooses.

## Open questions for the Owner (short)
- **O1 Map tiles.** A map needs a tile provider; free public tiles forbid heavy use and send positions abroad. Options:
  (a) no map for now — coordinates + "use my position" (recommended for W1–W3); (b) a paid provider; (c) host our own tiles
  in the Saudi region (infra cost). Blocks only the map, nothing else.
- **O2 Web punch for the pilot.** May an employee check in from the browser (needed until the phone app, Phase 5)? Recommended:
  yes, per policy, off by default.
- **O3 180 days** for the coordinates of outside-fence punches (inside-fence punches keep none). Recommended: yes; claude-research
  confirms the legal basis under PDPL before S1 merges. The PDPL note below supports **yes, 180 days as default and
  maximum** (company setting 30–180), basis contract + legitimate interest, not consent; Counsel C1–C3 stay open.
- **O4 App attestation (before M1, Phase 5).** Should the phone app prove it is our genuine app on an untampered phone
  (Google Play Integrity / Apple App Attest, external services; only an integrity token goes to Google / Apple, never a
  position) and sign each punch with a phone-held key? Recommended: **yes, at M1** — no fee at our volume (free quotas;
  to confirm at M1), about one week of mobile + server work. Without it a punch stays a claim (security F4). Blocks nothing before M1.

## Decided here (record; claude-orch may overrule)
Default policy BLOCKED; new policy channels MOBILE only; radius 50–5000 default 150; accuracy gate 100 m; position older than
120 s refused; server time is the punch time; one phone per employee, approval replaces the old; binding does not touch web
sessions; coordinates rounded to 4 decimals (≈ 11 m) and kept only outside a fence (and only when the policy keeps them);
new rights `time.punch.self`, `time.punch.position.read`, `time.device.manage`, `privacy.hold.manage`.
Folded from the reviews (2026-12-21): channel from the session's client kind (T-0245); device gate by client kind on all
routes; idempotency key per employee; notice acknowledgement (not consent) in `privacy_notice_acks`; retention setting
30–180 default 180; build order S1 → S4 → S2 → S3.

## PDPL note (O3)
> **Folded into the slices on 2026-12-21 by claude-ux** (§1, §2, §3, §4, §4a, §5, §6, S2, S3, S4, W1, W2, W3, M1). The
> slice text is what builders follow; this note stays as the reasoning.

> claude-research, 2026-12-21. **Non-legal engineering reading**, not legal advice; the points marked **Counsel** go to a
> Saudi-licensed lawyer (pdpl-checklist §14). Sources read in full on 2026-12-21: PDPL English text (S1 in
> `knowledge/pdpl-checklist.md` §0, https://sdaia.gov.sa/en/SDAIA/about/Documents/PersonalDataProtectionLaw.pdf) and the
> Implementing Regulation (S2, https://sdaia.gov.sa/en/SDAIA/about/Documents/ImplementingRegulation.pdf). The Arabic Umm
> Al-Qura text binds; these are SDAIA translations. "L" = Law, "IR" = Implementing Regulation. Labor Law articles from
> `knowledge/saudi-labor-rules.md` (R-DP-04, R-DP-06, HIGH). The Oct 2026 draft IR amendments: a search on 2026-12-21 found
> commentary on the consultation only, no adoption notice (UNVERIFIED; checklist Q12), e.g.
> https://www.akingump.com/en/insights/alerts/saudi-data-and-ai-authority-proposes-amendments-to-implementing-regulations-of-the-pdpl-10-key-proposed-changes.

**Verdict.** The design fits the PDPL. Two changes are needed before S2 merges: the acknowledgement is not consent, and
the notice must carry the full IR 4(1) list. The other points below are recommendations.

**1. What the data is.**
- A punch position is **personal data** (L 1(4): any data that may identify a person directly or indirectly).
- It is **not sensitive data**. The closed list in L 1(11) (origin, belief, criminal record, biometric, genetic, health,
  unknown parents) has no location. Because of that, legitimate interest (L 6(4)) is open to the controller. A selfie would
  add biometric data and close that door (already out of scope).
- **Roles.** The tenant company is the controller and we are its processor (pdpl-checklist §1). The legal basis, the notice
  and the DPIA/LIA are the company's. The product ships defaults and templates the company can edit.

**2. Legal basis to state (not consent).**
- **(a) Verdict, matched location, distance, flags, device id:** basis `contract`, L 6(2), "implementation of a previous
  agreement to which the Data Subject is a party". The employment contract makes the employer record attendance at the
  place of work (working hours, Labor Law Art. 98 ff.; absence and lateness feed pay).
- **(b) Raw coordinates of a non-inside punch:** basis `legitimate_interest`, L 6(4) + IR 16. The purpose is to verify an
  exceptional punch and to detect attendance fraud. IR 16(2) names "disclosure of fraud operations" as a legitimate
  interest. Conditions:
  - IR 16(1): lawful purpose, balance with the employee's interests, no sensitive data, within his reasonable
    expectations. The notice is what makes it "expected".
  - IR 16(3): the company documents a balancing assessment (LIA) **before** processing. We ship a pre-filled LIA paragraph
    in the attendance DPIA template.
  - L 6(2) alone may cover (b) too. **Counsel C1:** is contract enough for the coordinates, and must the company's Work
    Regulation (لائحة تنظيم العمل) mention location-checked self-punch?
- **Why not consent.**
  - Consent must be "given freely" (IR 11(1)(a)). That is doubtful between an employer and an employee.
  - Consent can be withdrawn at any time (L 5(2), IR 12(1)), and processing must then stop (IR 12(3)). Attendance proof
    could not survive a withdrawal.
  - Consent is not needed at all when an L 6 case applies.
- **Text for the notice (Arabic first, per the IR 4(1)(c) wording).** Draft for claude-ux:
  «نقرأ موقعك مرة واحدة عند الضغط على تسجيل الحضور أو الانصراف، لتنفيذ عقد العمل (التحقق من الحضور في مكان العمل).
  وإذا كان التسجيل خارج نطاق مواقع العمل نحتفظ بالإحداثيات للتحقق منه ومنع التلاعب (مصلحة مشروعة لصاحب العمل)».

**3. Notice vs acknowledgement. Card changes C-1 and C-2 (must-do).**
- **C-1.** §4 and S2 say the acknowledgement "records the employee's acknowledgement in the consent ledger".
  - The ledger (spec ux/04 §2) is a ConsentRecord list. It has a "withdraw" action whose effect is "this use of the data
    stops immediately".
  - A record there would declare consent as the basis and offer a withdrawal the design cannot honour. That is
    misleading, and L 11(2) forbids misleading collection.
  - Store it as a **notice acknowledgement** instead: subject, notice key `time.self_punch`, text version, shown/acknowledged
    at, channel. It has no withdraw action.
  - Either a `kind = NOTICE_ACK` on the ledger (shown under its own label) or a small `privacy_notice_acks` table. claude-db
    and claude-backend choose; the S2 endpoint wording changes accordingly.
  - A new text version (for example a changed retention period) shows the notice again (IR 4(6) for any new purpose).
- **C-2.** The notice must contain the IR 4(1) list, not only "what is read / kept / how long":
  - (a) the company's identity and privacy contact;
  - (b) the DPO contact, if any;
  - (c) the legal basis and the purpose (above);
  - (d) the retention period;
  - (e) his rights (L 4: access, copy, correction, destruction) and how to use them;
  - (g) that the position is **mandatory for a self-punch**, and the consequence of refusing (L 13(5)): he cannot
    self-punch, and HR records his attendance by the other channels;
  - recipients, and that the data stays in the Kingdom (L 13(4));
  - (f) "how to withdraw consent" does not apply, so it is left out.
  - Values (a), (b), (d) come from company settings and the data map, not hard-coded text.
  - IR 4(5) adds items for "continuous monitoring": the protection measures. One position at a tap is not continuous
    monitoring in our reading, but the extra line costs nothing. Add "how we protect it".
  - Acknowledging is not agreeing. The button says «اطلعت» (I have read), not «أوافق» (I agree).
- L 12 (privacy policy before collection): the company's employee privacy policy must list self-punch positions. Our policy
  template gains one line, generated from the data-map rows.

**4. Minimisation: is "no coordinates inside a fence" enough?**
- Yes, it is the core of it: the location id proves the place (L 11(3), IR 19(1)-(2): collect and keep the minimum per
  purpose, with a data map).
- **(should)** Round to **4 decimals (≈ 11 m), not 5 (≈ 1 m).**
  - The accuracy gate accepts up to 100 m (default), so 1 m precision is false precision.
  - 11 m still shows which building or client site he was at.
  - This is a design choice, not a legal rule.
- **(should)** In `ANYWHERE` with few or no fences, every punch of a field employee is "outside". The table then becomes a
  twice-a-day location history for 180 days, which is the heaviest case.
  - Add a policy flag `keep_outside_position` (default **true**) so a company that will not review positions keeps none.
  - Name this case in the DPIA.
- **(must, already in the card, add a test)** Coordinates never in logs. The request body of `POST /v1/me/punches`
  carries lat/lng. Add an S2 test that the HTTP tracing layer and error reports do not record the body, and that 422
  refusals (which store nothing) do not log the position either.
- **(note)** `distance_m` + nearest location name on an outside punch is coarse location data kept as long as the punch.
  That is acceptable as part of the attendance record. List it in the data map as `PII`, basis `contract`, retention =
  attendance records, and do not leave it out of the map.
- Device rows already avoid IMEI/serial/advertising id and keep `last_seen_on` as a date, which is good minimisation.

**5. Retention: keep 180 days as the default and maximum.**
- PDPL sets no number. L 11(4), L 18(1) and IR 8(1)(b) require destruction without undue delay once the purpose ends.
- The purpose here is to settle an exceptional punch, including the disciplinary path it can open. That path is bounded by
  the Labor Law:
  - a charge within **30 days** of discovery (Art. 69);
  - the penalty within **30 days** after the investigation ends (Art. 69);
  - the employee's grievance within **30 days**, the employer's answer within **15**, and an objection before the labor
    court within **30** (Art. 72 as amended 2025; model Work Regulation Art. 71).
  - In total that is roughly 135 days plus the investigation itself. **180 days covers the full chain from the punch date**
    with a small margin. A shorter period (for example 90) could destroy the proof while a grievance is still open.
- Past 180 days the purpose has lapsed.
  - A case that is actually opened is kept by a **legal hold** (L 18(2)(b): data tied to a case before a judicial
    authority is kept until it ends).
  - The card's per-employee hold already does this. Prefer letting the hold be placed from the disciplinary or grievance
    record of that punch.
- **(should)** Make it a company setting `time.punch.position.retention_days`, range **30–180**, default **180**, so a
  company may keep less but never more. The notice shows the company's value.
- **Counsel C2:** does any MHRSD or GOSI rule set a minimum keeping period for attendance evidence? Checklist Q13 is still
  open. It would affect the attendance record, not the raw coordinates.

**6. DPIA.**
- IR 25(1)(c) requires a DPIA for processing that "by [its] nature require[s] continuous monitoring" or uses "new
  technologies".
- Geofenced punching is arguably one or both. **Counsel C3:** is a DPIA mandatory for it?
- Either way, pdpl-checklist §9 already plans an attendance/mobile DPIA template. Add self-punch positions to it, together
  with the LIA of §2(b) and the `ANYWHERE` case.

**7. Card changes, in short** (for claude-ux / claude-orch; I edited only this section):
1. **C-1 (must, S2):** a notice acknowledgement, not a consent-ledger entry, and no withdraw action.
2. **C-2 (must, S2 + W2):** notice content per IR 4(1) + L 13 as in §3, values from settings, «اطلعت» button.
3. **(must, S2)** a test that no position reaches logs, traces or error reports, refusals included.
4. **(should, S1/S2)** round to 4 decimals (≈ 11 m).
5. **(should, S2/S4)** `time.punch.position.retention_days` 30–180, default 180.
6. **(should, S2)** policy flag `keep_outside_position`, default true.
7. **(should, S4)** data-map rows:
   - coordinates: basis `legitimate_interest`, purpose "verify an exceptional punch / prevent attendance fraud";
   - verdict, distance and location: basis `contract`;
   - plus a legal hold placeable from a disciplinary or grievance record.
8. **(Owner O3)** answer "yes, 180 days" stands, with the reasoning of §5. S1 does not depend on any of the above. Only
   S2, S4 and W2 do.

## Security review (design)
> **Folded into the slices on 2026-12-21 by claude-ux**: every B control of S2, S3, S4, W2 and M1 is now an acceptance
> line of its slice; F1–F5 changed §1, §3, §5, S2, S3, S4 and the build order. H items stay here for T-0116.

> claude-security, 2026-12-21, design-level threat review before S2/S3 start (S1 in build). Read: this card at main
> 8cb26c67, the PDPL note above (not repeated here), `bins/api/src/{middleware.rs,throttle.rs,routes/me.rs}`,
> `migrations/{0004,0040,0041}`, `crates/access/src/scope.rs`, `crates/approvals/src/engine.rs`. Static design reading only.
> **B** = blocks the slice's merge in review (fast-lane classes: other company's data, a way round a right / policy /
> binding check, data loss or personal data shown to someone without the right). **H** = hardening, goes to T-0116 when the
> slice merges. Each line is written as a test the builder can add.

**Findings that change the design (read first)**
- **F1 — the channel is chosen by the client.** `POST /v1/me/punches` takes `channel` from the body, and `sessions` (0004)
  has no client kind. A browser session can send `channel: "MOBILE"` with an invented `X-Device-Key`: it then passes a
  MOBILE-only policy, and with binding on, the first-bind rule binds the browser as "his phone". Fix: the channel is derived
  on the server from the session (a client kind written at sign-in from the OIDC client, web vs app); the body field must
  match it or the punch is refused. Until app sessions exist (Phase 5) every `MOBILE` punch is refused `CHANNEL_NOT_ALLOWED`.
- **F2 — `BLOCK_APP` keyed on the header can be skipped.** §5/S3 apply `BLOCK_APP` only to requests that *carry*
  `X-Device-Key`; an app session that drops the header is treated as web. Fix: `BLOCK_APP` and `BLOCK_PUNCH` key on the
  session's client kind; an app session without a valid key is `DEVICE_NOT_BOUND`. `BLOCK_APP` also covers every
  authenticated route an app session calls (inbox, tasks, approvals), not only `/v1/me/*`.
- **F3 — the idempotency key must be scoped to the employee.** The only existing pattern (0041) is unique per tenant. A
  per-tenant key that "returns the first answer" would hand one employee another's punch answer (time, place, distance).
- **F4 — position, accuracy and `mocked` are claims, not proof.** Browser devtools and any HTTP client can send any point
  with `accuracy_m: 5`, `mocked: false`. The fence check stops casual misuse only; the UI and the policy screen must not
  call a punch "verified". Real proof needs app attestation (Play Integrity / App Attest), an external service → Owner
  question for M1, not this card.
- **F5 — S4 depends on parts that do not exist yet.** No per-employee legal hold (only `files.legal_hold`, 0040), no consent
  ledger / notice table, no data-map seed in the code today. S4 cannot "skip held rows" against nothing: build the hold
  (or the link to an open correction / violation) in S4 or before it.

**S1 — fences, punch columns, groups, policy kind**
| ID | Control (testable) | |
|---|---|---|
| S1-1 | RLS ENABLE + FORCE + `tenant_isolation` on `time_punch_positions`, `time_punch_location_groups`, `…_items`, `time_punch_policy_overrides`; isolation suite reads/writes B-rows from A → 0 rows / refused. | B |
| S1-2 | Every new reference is a composite FK `(tenant_id, id)`: `time_punches.work_location_id`, `device_id` (S3), group items → `work_locations`, override → `time_policies`, positions → `time_punches`. FK probe with another tenant's id gives the same error as a random id (no oracle). | B |
| S1-3 | Fence PUT/DELETE, group CRUD, override PUT/DELETE, `…/punch-policy/effective`: right + data scope on the employee / location; out of scope or other tenant → 404; permission-matrix rows. | B |
| S1-4 | Positions table: no UPDATE grant; the runtime role is not BYPASSRLS; no SECURITY DEFINER function reads it. | B |
| S1-5 | Fence change audited with before/after (company coordinates may be in audit); punch-side audit events carry ids, verdict, flags only (test greps the event JSON for `latitude`). | B |
| S1-6 | Override names a policy of kind `PUNCH_LOCATION` only (else 400); fence edit needs the HR-level right, not a location manager's scoped right (a manager could otherwise widen a fence to 2000 m around any place). | H |

**S2 — the self-punch**
| ID | Control (testable) | |
|---|---|---|
| S2-1 | F1: channel from the session's client kind; body `channel` ≠ session kind → 422 `CHANNEL_NOT_ALLOWED`; `MOBILE` refused while no app session kind exists. | B |
| S2-2 | Every decision is the server's: body has no `employee_id`, `verdict`, `location_id`, `punched_at`; unknown fields → 400 (`deny_unknown_fields`); the punch always lands on the caller's own employee; a member with no employee → no row. | B |
| S2-3 | F3: `Idempotency-Key` required (missing / not a uuid → 400); stored on the punch with a unique index `(tenant_id, employee_id, idempotency_key)`; same key from another employee is a separate key; same key + different body → 422 `IDEMPOTENCY_KEY_REUSED`. | B |
| S2-4 | `punched_at` = server clock (DB `now()`), never from the client; `captured_at` older than 120 s **or more than 30 s in the future** → `STALE_POSITION`; `captured_at` is not stored. | B |
| S2-5 | Input bounds: lat −90..90, lng −180..180, finite numbers only, `accuracy_m` > 0 and ≤ 10 000; else 422 before any DB call (a NaN would make every distance test false and every CHECK fail as 500). | B |
| S2-6 | No position in logs, traces, error reports, metrics labels or 4xx bodies: log-capture test over a 201, every 422 code and a 400 JSON rejection (serde messages echo values — use a fixed message). | B |
| S2-7 | `GET /v1/time/punches/{id}/position`: `time.punch.position.read` **and** data scope on the punch's employee; out of scope / other tenant / none kept → 404 (one answer, no oracle); every 200 writes audit `time.punch.position.viewed` (actor, punch id, employee id; no coordinates). | B |
| S2-8 | Punch lists, day view, month sheet, exports, notifications, e-mails never carry lat/lng (contract test: no `latitude` property outside the position endpoint and `punch-status.allowed_locations`). | B |
| S2-9 | CSRF: a cookie session without `X-CSRF-Token` → 403 on `POST /v1/me/punches` and the notice acknowledgement (no exemption added to `middleware.rs`). | B |
| S2-10 | Settings `time.self_punch.*` writable only with `time.shift.manage` (a generic settings writer without it → 403); changes audited. | B |
| S2-11 | Rate limit keyed on the membership, not the client IP (one office shares one IP); reuse `governor` as in `throttle.rs`. Note: the limiter is per api process (limit × processes). | H |
| S2-12 | Plausibility flags (record, do not refuse): impossible travel since the last punch (> 200 km/h), the same coordinates repeated exactly on different days, accuracy reported as exactly round numbers; HR filter on the flag. | H |
| S2-13 | Minimum gap between two punches of the same direction (e.g. 60 s) → 409 `TOO_SOON` (double taps with two keys). | H |
| S2-14 | `OUTSIDE_FENCE.nearest` only among the locations his policy allows (no probing of other fences); managers see the verdict, and distance only with HR rights (a field employee's distance to the office twice a day is a coarse track). | H |

**S3 — device binding**
| ID | Control (testable) | |
|---|---|---|
| S3-1 | F2: `BLOCK_APP` / `BLOCK_PUNCH` decided by the session's client kind; app session with no / malformed key → `DEVICE_NOT_BOUND`; `BLOCK_APP` covers every authenticated route of an app session except an explicit allow-list (own devices, binding request create/withdraw, sign-out). A test walks the router: any new route is blocked by default. | B |
| S3-2 | Key format checked (32 bytes, base64url, else 400); only the hash stored; the key and its hash never in logs, audit, approval payloads or API answers (log-capture + DB read test). | B |
| S3-3 | One ACTIVE device per employee and one ACTIVE `key_hash` per tenant enforced by partial unique indexes; two parallel first-bind requests with different keys → exactly one ACTIVE (concurrency test). | B |
| S3-4 | Lookup by key only inside the caller's tenant under RLS; no API takes a key / hash / device id and returns its owner; `DEVICE_BOUND_TO_OTHER` body has no name, employee id or device id. | B |
| S3-5 | Binding request: the hash comes from the request's own `X-Device-Key`, never from the body; refused at creation when that key is ACTIVE for someone else; re-checked at approval under row lock (bound elsewhere meanwhile → request fails closed, nothing changes). | B |
| S3-6 | The requester never decides his own binding request (engine rule, spec §6) — test with a chain where he is his own manager. | B |
| S3-7 | HR list / release: `time.device.manage` + data scope; out of scope → 404; release reason required and kept on the frozen row; the release audited (ids only, never the reason text: s639-6); `time.device_binding.mode` writable only with `time.device.manage`. | B |
| S3-8 | Store `SHA-256(tenant_id ‖ key)` (or HMAC with a per-tenant key) so the same phone in two companies is not linkable in a DB dump. | H |
| S3-9 | First bind and every rebind: audit + a notice to the employee ("a phone was linked to your account"), so a colleague who signs in first with his password is seen. `DEVICE_BOUND_TO_OTHER` attempts counted per employee and shown to HR. | H |
| S3-10 | W1 warns when the `time.device_binding` chain has an `AUTO_APPROVE` step (binding then means nothing). Binding requests limited (one open + 3 per day). | H |

**S4 — retention and data map**
| ID | Control (testable) | |
|---|---|---|
| S4-1 | F5: a position is not deleted while a hold exists (per-employee hold, or an open punch correction / violation tied to that punch); test with held and not-held rows. | B |
| S4-2 | Every deleted position id goes to the deletion ledger (ADR-0013 A1.8); restore drill replays it: a restored backup does not bring the coordinates back. | B |
| S4-3 | The job runs per tenant under that tenant's context with the normal app role (no BYPASSRLS); if a definer function is used: fixed `search_path`, no row input, deletes only `purge_after < current_date`, EXECUTE only for the job role; audit with counts only. | B |
| S4-4 | DSR export of employee X contains X's positions only (isolation test with two employees and two tenants). | B |
| S4-5 | Retention setting 30–180 (PDPL note item 5) clamps `purge_after` at write; a lowered setting also shortens rows already kept (next run). | H |

**W2 — employee punch in the browser**
| ID | Control (testable) | |
|---|---|---|
| W2-1 | Position only in the POST body: never in a URL, query string, `localStorage` / `IndexedDB`, analytics or an error reporter (e2e asserts the request URL and storage). | B |
| W2-2 | Geolocation asked only after the button tap (no watch, no `watchPosition`, no prefetch on page load); `maximumAge: 0`. | B |
| W2-3 | `Permissions-Policy: geolocation=(self)` on the web app, so no embedded third-party frame can read the position. | H |
| W2-4 | The chip and texts never say "verified location" for a web punch (F4). | H |

**M1 — phone app (Phase 5)**
| ID | Control (testable) | |
|---|---|---|
| M1-1 | Foreground permission only: no `ACCESS_BACKGROUND_LOCATION`, no `UIBackgroundModes: location`, no `expo-task-manager` location task (CI check on `app.json` / the built manifest). | B |
| M1-2 | Device key in `expo-secure-store` with `WHEN_UNLOCKED_THIS_DEVICE_ONLY` and excluded from Android Auto Backup, so a backup restored on a new phone does not clone the binding. | B |
| M1-3 | Key sent only over TLS in `X-Device-Key`; never logged, never in crash reports. | B |
| M1-4 | App attestation (Play Integrity / App Attest) and a device-held key pair that signs each punch instead of a bearer key: Owner question (external services) before M1. | H |
| M1-5 | Certificate pinning for the API host. | H |

**Manager tracking (across slices).** One position per tap, no endpoint takes a position except `POST /v1/me/punches`, no
"ask for location" push, no background location (M1-1), raw coordinates only with `time.punch.position.read` and every
read audited (S2-7). Remaining risk: a company can grant that right to managers and run `ANYWHERE` without fences, which
keeps two positions a day per field employee for 180 days — the PDPL note's `keep_outside_position` flag and the DPIA cover
it; also H: alert HR admins when one reader opens more than 50 positions in a day.

**Blockers per slice, short:** S1: S1-1..5 · S2: S2-1..10 (F1 channel from session, F3 idempotency per employee, position
read right + scope + audit, no coordinates in logs / lists) · S3: S3-1..7 (F2 block by session kind, all routes; one ACTIVE
per employee and per key; key never stored or shown) · S4: S4-1..4 (hold, deletion ledger, no BYPASSRLS) · W2: W2-1..2 ·
M1: M1-1..3. Card text to change (by the card owner): §1/§5/S2/S3 "channel" and the `BLOCK_APP` middleware sentence (F1,
F2); S2 Idempotency-Key sentence (F3); S4 dependency (F5).

## Evidence
- Card only, no code. Reading list: main 9a99a689 — `backend/migrations/{0019,0033,0046,0066,0067,0068}`,
  `backend/crates/attendance/src/{punches.rs,policies/**,corrections.rs}`, `backend/bins/api/src/routes/people_file.rs`,
  T-0237 card, spec ux/04, `phases/ROADMAP_CORE_HR.md` (rows A7, A9, A10); private reference notes (see Sources).
- PR and merge SHA: see Log.
- Card: PR #578 ("T-0242: card — employee self check-in/out"), merged as 32c1f789 (32c1f78934640ac02bc51248701aa3806a66b581).
- S1 (claude-backend, branch `task/T-0242-s1-self-punch`, migration 0072): see the S1 PR and the daily report
  `reports/daily/2026-12-21_claude-backend_T-0242-s1.md`.
- S1 PR #607 (branch `task/T-0242-s1-self-punch`). Local: fmt clean; clippy -D warnings clean (attendance, people, api, db,
  isolation suite, with tests); unit tests attendance 106/106, people fences 3/3; contract check against the dumped server OK.
  DB/API tests in CI. Migration 0072 SQL sha256 `f757f729dab63967`.
- W1 (claude-web, branch `task/T-0242-w1-web`, from S1 head e4559f69, then main after #607 merged as a2697bb8): page
  `/admin/time/punch-places` (`web/src/modules/time/punchPlaces/**`: locations + fences, place policies, location groups),
  Settings > Attendance link `punch_places`, employee file tab "Attendance" (`people/file/attendancePunchPolicy.tsx`),
  PUNCH_LOCATION in the shared policy list / dialog (`time/policies/{PoliciesPage,PolicyDialog,policyModel}`), mocks
  `web/src/mocks/punchPlacesHandlers.ts` + PUNCH_LOCATION rules in `timePoliciesHandlers.ts`, ar + en strings
  (`time.json`, `schedule.json` policies.*, `admin.json` hub link, `people.json` tab name). Outside the W1 lock list, all
  in web/**: `app/App.tsx` (one route), `time/paths.ts`, `time/policies/**`, `people/EmployeeProfilePage.tsx` (tab),
  `mocks/mockApiClient.ts`. Local, one file at a time:
  `punchPlaces/punchPlaces.test.tsx` 16/16, `punchPlaces/punchPlacesModel.test.ts` 9/9,
  `people/file/attendancePunchPolicy.test.tsx` 6/6, existing `policies.test.tsx` 12/12, `policyModel.test.ts` 8/8,
  `settings.test.tsx` 51/51, `people.test.tsx` 15/15, `employeeFile.test.tsx` 9/9, `routing.test.tsx` 6/6,
  `lazyNamespace.test.tsx` 3/3, i18n package 32/32; tsc and eslint in CI (local tsc / eslint printed nothing on this machine — not trusted; CI caught one arbitrary grid value and an optional `version`, both fixed). Build and
  full suite in CI. Not in W1 (server not there yet): `keep_outside_position` (S2 adds it to the rules shape; the contract
  refuses unknown fields), company settings `time.self_punch.*` (S2) and `retention_days` (S4), device-binding tab (S3),
  privacy contacts (S4). PR: see Log.

- S4 PR #632 (claude-backend, branch `task/T-0242-s4`, migration 0078). No local cargo build (machine limit); rustfmt
  clean (`cargo fmt --all`, no build); contract client regenerated with node (`contracts/tools` generate + its node tests).
  CI is the evidence for clippy, unit, DB, isolation, matrix and contract drift. Tests: `crates/privacy/tests/privacy_db.rs`,
  `crates/discipline/tests/punch_retention_db.rs` (S4-1..4: held vs not-held, ledger, tenant A never touches B, no DELETE
  for app_user, DSR export X only), unit tests in privacy + tenancy (bounds 29/181). Deviations: lift is
  `POST /v1/privacy/legal-holds/{hold_id}/lift` (a hold is never deleted); the deletion ledger writes through `LogLedger`
  until the ADR-0013 A1.8 bucket exists (restore-drill replay = infra, issue 2026-12-25_T-0242-s4-deletion-ledger-bucket);
  the DSR route itself comes with the privacy-center card (`attendance::punch_export` is its input). Extra paths beyond the
  S4 lock: `attendance/src/punch_export.rs`, `discipline/tests/punch_retention_db.rs`, `access/src/catalog.rs` (one row),
  `bins/api/src/openapi.rs` (tag), `bins/api/tests/permission_matrix.rs`, `tests/isolation/src/fixture.rs`,
  `tests/isolation/tests/sql_layer.rs`. Not done: role label i18n for `privacy.hold.manage` (claude-web, packages/i18n).

- S2 PR #636 (claude-backend, branch `task/T-0242-s2`, migration 0079). No local cargo, npm or tests (machine limit); rustfmt
  clean on every changed Rust file; contract lint clean and client regenerated with node. CI is the evidence (see Log).
  Tests: `crates/attendance/tests/self_punch_db.rs` (ANYWHERE keeps a rounded position outside and none inside, purge_after
  = punch day + retention and never past today + 180, ensure_schedule on the first kept position, retention change =>
  re-acknowledge; keep_outside_position false => nothing kept + new notice version (A2); every refusal code writes no row;
  NO_FENCED_LOCATION; idempotency replay / reuse / per employee; SCHEDULE published place > record, draft ignored, DB refuses
  a place on an org-unit row; position read hr 200 audited without coordinates, manager/staff 403, inside/unknown/out of
  scope 404; notice values, stale version 409, other channel 400, one ack row), `bins/api/tests/self_punch_api.rs` (CSRF 403
  on both POSTs, unknown body field 400 naming no value, Idempotency-Key REQUIRED / INVALID_VALUE, WEB session claiming
  MOBILE 422, SELF_PUNCH_OFF 422 body, status, ack 404/400/201, 7th attempt 429, MOBILE_APP session refused, position 403),
  `bins/api/tests/self_punch_logs.rs` (no coordinate in logs), unit tests (bounds, idempotency text, redacted Debug, header,
  rate limit), permission matrix (3 self routes + position route), isolation FK probe for the shift place.
  Reviews: claude-db APPROVE 0079, stripped hash c60d758a6fc35954116fc6401b6451626733a352768af1ba0feae48597910500
  (comment 8060687470; rows d0079-1..4 in records PR #637); claude-security APPROVE (comment 8060717791; rows s636-1..10 in
  records PR #638). Deviations: new PunchRecord fields (verdict, location, distance_m, accuracy_m, flags) and
  RosterAssignment.work_location_id are always sent but not `required` in the contract (like `note`) so the existing web
  mocks compile; W2 marks them required. Group targets for location policies, refusal metrics and the employee day view
  are not in S2. `time.punch.self` is given to every role (like correction.submit). Extra paths beyond the S2 lock:
  `attendance/src/punch_location/**` (shift place, keep_outside_position), `attendance/src/{lib.rs,punches.rs}`,
  `access/src/catalog.rs`, `packages/i18n/locales/{ar,en}/roles.json` (two labels), `tenancy/tests/tenancy_db.rs`,
  `bins/api/tests/permission_matrix.rs`, `tests/isolation/src/registry.rs`, `backend/migrations/AREA.md`. s632-1 stays open:
  the switch defaults to off (operator kill switch = s636-8).

- S3 PR #639 (claude-backend, branch `task/T-0242-s3` from main 3685850d, migration 0080). No local cargo, npm or tests
  (machine limit); rustfmt (binary) on every changed Rust file; contract written by hand and the client spliced by hand in
  the generator's format (CI drift + freshness check is the proof). CI is the evidence (see Log).
  Tests: `crates/attendance/tests/devices_db.rs` (first bind, verdicts, only the hash stored, no key in audit or approval
  facts, member without employee never bound, two parallel first binds -> one ACTIVE, binding request through the default
  chain and through a company chain (ROLE hr_admin) with the requester refused on his own, reject, FAILED when the key got
  bound elsewhere, withdraw + NOT_PENDING, HR list / release + reach, phone punch under BLOCK_PUNCH writes `device_id`),
  `bins/api/tests/device_gate_api.rs` (walks every documented route with an unbound MOBILE_APP session under BLOCK_APP:
  all DEVICE_NOT_BOUND except the allow-list; missing / malformed / other key; BLOCK_PUNCH vs BLOCK_APP x bound / unbound x
  MOBILE_APP / WEB for read, request, punch; DEVICE_BOUND_TO_OTHER names nobody; a WEB session with a key never binds),
  `bins/api/tests/device_gate_logs.rs` (key and hash never in logs), unit tests (key format, gate, decisions, setting
  right), permission matrix (5 routes), isolation row + 4 FK probes, db TENANT_TABLES 120.
  Deviations: one table holds phones and binding requests (statuses PENDING / REJECTED / CANCELLED / FAILED beside ACTIVE /
  REPLACED / RELEASED; platform and label optional for a first bind); the gate's refusal is 403 with detail
  `x_device_key` DEVICE_NOT_BOUND / DEVICE_BOUND_TO_OTHER, the punch's stays 422; a malformed key is DEVICE_NOT_BOUND at
  the gate and 400 INVALID_VALUE on the binding request; with mode OFF a phone punch carries no `device_id`; the release
  reason is kept on the row and never audited (the release itself is); the allow-list has no GET /v1/auth/session (M1
  decides); the hash is SHA-256(tenant id || key) (hardening S3-8 done). Not done -> T-0116: S3-9 (notice to the employee
  on a bind, refused-attempt counts), S3-10 (rate limit binding requests, W1 warning on an auto-approving chain).
  Extra paths beyond the S3 lock: `attendance/src/{lib.rs,decision.rs,self_punch.rs}`, `attendance/Cargo.toml` +
  `Cargo.lock` (base64, sha2: already in the tree), `tenancy/src/settings.rs` + its DB test, `access/src/catalog.rs`,
  `approvals/src/{kinds.rs,money.rs,request_names.rs}` + `approvals/tests/approvals_db.rs`, `reports/src/request_words.rs`,
  `bins/api/{ops/builtin_request_facts.sql,src/routes/me_punch.rs,tests/{permission_matrix,money_types,self_punch_api}.rs}`,
  `bins/worker/src/main.rs`, `packages/i18n/locales/{ar,en}/roles.json`, registries (`crates/db/tests/common/mod.rs`,
  `tests/isolation/**`, restore-drill seed), `backend/migrations/AREA.md`.

- W2 PR #648 (claude-web, branch `task/T-0242-w2-punch` from main 6870d27d). No local npm (machine limit); CI is the
  evidence. Tests `web/src/modules/me/punch/punch.test.tsx`: card shown / hidden (off, 403, 404, BLOCKED, phone only, load
  error), notice lines from `punch-status.notice` (DPO on/off, retention 30, none kept, contact fallback, no «أوافق» /
  «موافقة» / «موثّق»), «ليس الآن» sends nothing and reads no position, 409 reload, after «اطلعت» one `getCurrentPosition`
  with maximumAge 0 and no `watchPosition`, POST URL without query, position in the body only, storages empty, inside /
  outside chips, browser denied / unsupported send nothing, OUTSIDE_FENCE nearest + correction link, lost answer → same
  key, refusal codes, 429, English, model units. Contract: S2 fields required (claude-backend commit 6bd6840d).
  Reviews: claude-security APPROVE (review 6507066023, records PR #649, s648-1..6), claude-ux APPROVE (review
  6507069944, records PR #650, u648-1..12); u648-1, u648-6, u648-12 fixed in the PR, the rest → T-0116.
  Open for W2 acceptance: the Playwright spec (claude-qa, `reports/issues/2026-12-25_T-0242-w2-playwright-spec.md`).
  Playwright spec written (claude-qa, 2026-12-25): `tests/e2e/specs/self-punch.spec.ts`, 12 tests, all pass in CI `e2e` (run 51783786341)
  (no local run, machine limit). Plain dev server + `page.route` for every `/v1/**` call (the MOCK client answers inside the
  page, so it can neither refuse nor lose an answer on demand, nor show the real request); Playwright geolocation + counters.

- W3 + W1 leftovers (claude-web, branch `task/T-0242-w3-hr` from main 3d57e3f1). No local npm (machine limit); CI is the
  evidence. Built: `/time/punches` place facts per punch (verdict + place by name, "N m from the nearest place", accuracy,
  flags), filters all / outside / mocked over the loaded pages, outside-the-fence count per day, "show position" only with
  `time.punch_position.read` and only on a self-punch not plainly inside (`mayHavePosition`): a dialog with the audit line
  first, the coordinates read on «اعرض الإحداثيات» (text + copy, no map link, gone on close; 404 = "none kept", 403 =
  right needed). Daily board today: tiles + filters for outside / mocked, a marker per punch; no coordinates anywhere in a
  list. Employee file attendance tab: punch phones (`people/file/attendanceDevices.tsx`, `time.device.manage` only; 404 =
  not available; date only, never a time) with release (reason 3–300, 409 NOT_ACTIVE / 404 said and list reloaded). W1
  leftovers: tab «ربط الجوال» on the punch places page (three radio cards, limits, chain link to the request designer,
  read-only text without `can_change`); `keep_outside_position` checkbox in the place-policy dialog (always sent: the rules
  are replaced whole), with the ANYWHERE warning and the notice line (A2 holds: S2 bumps the notice version); settings list
  labels / hints / search words for `time.self_punch.enabled`, `time.self_punch.max_accuracy_m`,
  `time.punch.position.retention_days` (per-key OUT_OF_RANGE sentence «من 30 إلى 180 يوماً»), `time.device_binding.mode`
  (radio choices), `privacy.contact`, `privacy.dpo_contact`; `source.SELF_WEB` / `SELF_MOBILE` labels (were missing).
  Also w-s631-2 (T-0248): leave types list says «مقيّدة» when `audience_hidden` is true.
  Tests: `time/punchPlaces/hrPunchViews.test.tsx` (facts, no coordinate / no "verified", per-day count, filters, manager
  without the right sees no button, read only after the second press + audit line, 404, 403, copy, Arabic; daily board
  tiles and filter; binding tab save + read-only; keep flag sent false), `punchFactsModel.test.ts`,
  `selfPunchSettings.test.tsx` (labels, privacy contacts, retention 181 field error), `people/file/attendanceDevices.test.tsx`
  (hidden without right, list, none, 404, release body, 409, Arabic), updated `punchPlaces.test.tsx` /
  `punchPlacesModel.test.ts` (keep flag in the body), `leave/leaveTypesModel.test.ts`.
  Extra paths beyond the W1/W3 lock (all web/** or packages/i18n/**, no other open PR touches them): `time/{PunchesPage,
  DailyBoardPage,paths}.tsx`, `time/policies/{policyModel.ts,PolicyDialog.tsx}`, `settings/SettingControl.tsx`,
  `lib/permissions.tsx` (two codes), `mocks/settingsHandlers.ts` (six rows), `leave/{leaveTypesModel.ts,LeaveTypesPage.tsx,
  leaveTypesModel.test.ts}` (w-s631-2, T-0248 lock, no other holder), i18n `schedule.json`, `admin.json`, `leave.json`,
  `web/AREA.md`. Reviews: claude-security 6507626288 APPROVE (records #655), claude-ux 6507639309 APPROVE (records #656), rows u654-* / s654-* in T-0116; u654-1 fixed. Not done: the S3-10 auto-approve warning on the chain (T-0116), the `privacy.contact` warning when
  self-punch is on (u648-10 / A3), u617-1..5. PR, CI and reviews: see Log.

## Log
- 2026-12-25 claude-web: W3 + W1 leftovers built on branch `task/T-0242-w3-hr` (Evidence above); #648 review rows copied to T-0116.
- 2026-12-25 claude-qa: W2 Playwright spec `tests/e2e/specs/self-punch.spec.ts` on branch `tests/T-0242-w2-e2e` (issue
  2026-12-25_T-0242-w2-playwright-spec). PR / CI: see Evidence and the PR.
- 2026-12-25 claude-web: W2 claimed and built on branch `task/T-0242-w2-punch` (from main 6870d27d): punch card, notice
  dialog, the S2 contract fields marked required (claude-backend commit 6bd6840d). PR and reviews: see Evidence.
- 2026-12-25 claude-backend: S3 built, PR #639 (migration 0080); claude-security APPROVE (comment 8062757004, rows s639-1..10 all H -> T-0116, records PR #641); waiting for CI and the claude-db 0080 sign-off.
- 2026-12-25 claude-backend: S2 built, PR #636 (migration 0079); claude-db APPROVE 0079, claude-security APPROVE; waiting for CI green and claude-orch merge.
- 2026-12-25 claude-backend: S4 built, PR #632 (migration 0078); waiting for CI, claude-db 0078 sign-off and claude-security review.
- 2026-12-23 claude-qa (records, for claude-orch): Owner-delegated decisions recorded (O1 no map; O2 web per policy, off by
  default; O3 180 days default and max; radius 50–5000; one explicit default policy seeded BLOCKED) + decision A2 in S2.
  S1 merged #607 (a2697bb8); W1 merged #617 (96437735). Status line updated.
- 2026-12-22 claude-ux: copy brief for W2 + the S2/S3/S4 parts of W1/W3 + u617-1..5 → `specs/ux/18-self-punch.md`; linked
  from W2. Uses the recommended answers of O1 (no map), O2 (web per policy, off by default), O3 (180 days default and max).
- 2026-12-22 claude-web: W1 built on the S1 contract (Evidence above). Confirmed claude-backend's three one-line web fixes
  in #607 (they stay; the `location` keys they added now have strings and are used by the punch places page).
- 2026-12-21 claude-ux: folded the PDPL note (C-1, C-2, items 3–7) and the security design review (F1–F5, all B controls of
  S2/S3/S4/W2/M1) into §1–§6, S2–S4, W1–W3, M1; new §4a notice copy; build order S1 → S4 → S2 → S3; S1 text untouched
  except a one-line pointer to 4-decimal rounding; O4 (app attestation) added; new card T-0245 (session client kind).
- 2026-12-21 claude-ux: card written on claude-orch's brief (worktree `.claude/worktrees/ux-T0242`, from main 9a99a689).
