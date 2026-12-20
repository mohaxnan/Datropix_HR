# T-0242 — Employee self check-in / check-out: location policies, geofence, device binding

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · attendance (reference parity; source: the private reference notes, see PRIVATE-REPO.md) |
| Deliverable | Build-ready card: the employee records his own check-in / check-out (web now, phone app in Phase 5), checked against the company's location policy, a geofence per work location, and an optional one-phone binding |
| Role | card by claude-ux; builders claude-backend (S1–S4), claude-web (W1–W3), claude-mobile (M1, Phase 5) |
| Owner | claude-ux (card); each slice is claimed by its builder |
| Status | ACTIVE (card written; slices not started) |
| Priority | P1 (parity gap map 2026-12-20, item 4) |
| Depends on | T-0237 slice 1 (migration 0066 `time_policies`, merged), T-0200 (`work_locations`, 0046 / 0067, merged), T-0236 (approval chains, request types), T-0172 (employee groups, 0068 — only for S2 group targets) |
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
| `SELF_MOBILE` | employee, phone app | no | S2 server now; M1 in Phase 5 |
| `DEVICE`, `API` | punch machines, Open API | no | out of scope (roadmap line A9; device model question #191) |

- Company switch `time.self_punch.enabled` (default **off**): off = every self-punch is refused `SELF_PUNCH_OFF`; nothing
  changes for a company on upgrade.
- Channels are chosen **per location policy** (`channels: ["MOBILE"] | ["WEB"] | ["MOBILE","WEB"]`), not company-wide: office
  staff may punch from the browser while field staff must use the phone. **Default of a new policy: `["MOBILE"]`**
  (the reference's behaviour). Until the phone app exists (Phase 5) a company that wants self-punch adds WEB on purpose.
- Why web is allowed at all: the phone app is Phase 5; the pilot can only try self-punch in the browser. A browser cannot be
  bound to a person (see §5), so the web channel is weaker; the policy screen says so next to the box.

### 2. The five location policies (`time_policies.kind = 'PUNCH_LOCATION'`)
One more kind in the T-0237 engine: named, ordered, first by position wins, targets = all / org units / employees, and
(S2, when T-0172 offers it) employee groups. `rules` JSON (shape checked in Rust):

```
{ "mode": "SCHEDULE" | "ANY_COMPANY_LOCATION" | "ANYWHERE" | "BLOCKED" | "LOCATION_GROUP",
  "channels": ["MOBILE", "WEB"],          // at least one unless mode = BLOCKED (then ignored)
  "location_group_id": "<uuid>" }         // only and always with LOCATION_GROUP
```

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
- Per work location (S1): `latitude`, `longitude` (WGS84, `numeric(9,6)`), `fence_radius_m` (integer **50–2000**, default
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
  The browser gives none.
- **The instant is the server's.** `punched_at` = time the server receives the request; the client's `captured_at` is kept
  only to refuse a stale position (older than **120 s** → `STALE_POSITION`). No offline punches in this card (reference:
  unknown); an offline queue is an IDEAS.md entry, not a hidden behaviour.
- Double tap: header `Idempotency-Key` (uuid) — the same key returns the first answer; plus the existing unique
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
| **raw coordinates** | separate table `time_punch_positions` (punch id, lat, lng rounded to **5 decimals ≈ 1 m**, `purge_after`) | **only for punches NOT inside a fence** (`OUTSIDE` or `LOW_ACCURACY` or `MOCKED`); deleted after **180 days** by a job | employee (own); HR with the new right **`time.punch.position.read`** (not in the manager role by default) |

- A punch inside a fence keeps **no coordinates**: the location id is the proof. That is the minimisation choice.
- Coordinates never enter `audit_events`, logs, notifications, exports or e-mails. The audit event of a self-punch carries
  ids, verdict and flags only.
- Privacy notice: the first self-punch on a channel shows a short notice (what is read: one position at the moment of the
  tap; never tracked in the background; what is kept and for how long) and records the employee's acknowledgement in the
  consent ledger of the privacy center (spec ux/04 §2). Legal basis for the data map: employment contract / legitimate
  interest — a law check by claude-research before S1 merges (§Open questions O3).
- Data map rows (spec ux/04 §3): `time_punch_positions.latitude/longitude` = PII, purpose "proof of place for a punch outside
  the fence", retention 180 days, action DELETE; `time_devices.label` = NORMAL; `time_devices.key_hash` = SECURITY.
- DSR export of an employee includes his punches with verdicts and any coordinates still kept.
- Company locations' coordinates are company data, not personal data; the employee may see the fences he is allowed to use.

### 5. Device binding (phone channel only)
- Company setting `time.device_binding.mode`: `OFF` (default) · `BLOCK_PUNCH` · `BLOCK_APP`.
  - `BLOCK_PUNCH`: from an unbound phone the employee can read his data and send requests; a punch is refused
    `DEVICE_NOT_BOUND`.
  - `BLOCK_APP`: an unbound phone gets only the binding-request screen; every other `/v1/me/*` call from the app with an
    unbound device key is refused `DEVICE_NOT_BOUND`.
  - Web sessions are not phones: `BLOCK_APP` does not touch the web (login + MFA protect it). With binding on, **a web
    punch is still decided by the policy channels**; the policy screen warns "the web channel is not bound to a device".
- Device identity: on first start the app creates a random 32-byte key (`expo-crypto` `getRandomBytes`) kept in the
  Keychain / Keystore (`expo-secure-store`) and sends it in header `X-Device-Key` over TLS. The server stores only
  **SHA-256 of the key** (`sha2` crate) + platform (`IOS` / `ANDROID`) + a label from `expo-device` (e.g. "iPhone 15").
  No IMEI, serial, advertising id or phone number. Limit stated: a rooted phone can copy its own key; binding stops
  lending a phone, not a determined attacker.
- First bind: when the mode becomes non-`OFF`, the first app request of an employee with no ACTIVE device binds that key
  (a phone already signed in is bound on its next request; nobody is signed out).
- A key already bound to another employee of the same company → refused `DEVICE_BOUND_TO_OTHER`, no name shown. The
  same phone used for two companies is two separate tenants: no cross-tenant lookup.
- New phone → `POST /v1/me/devices/binding-requests` creates an approval request of the built-in type
  **`time.device_binding`** (module `time`). **Who approves is the company's chain for that type** (T-0236 designer: manager,
  unit head, location manager, a role, a group manager, a named person…); no approver is assumed in code. The type starts
  enabled with the engine's default chain and HR edits it like any other type.
- On approval: the new key becomes ACTIVE; the old one becomes `REPLACED` (one phone per employee — always; no "keep both").
  On rejection / withdrawal: nothing changes. One open request per employee (409 `REQUEST_OPEN`).
- HR (`time.device.manage`, new right, HR admin role by default) sees an employee's devices (label, platform, bound since,
  last seen date — date only) and can **release** one (status `RELEASED`, reason required, audited); the next app request
  of that employee then binds by itself (first-bind rule).
- `last_seen_on` is a DATE updated at most once a day: no movement history is built from device rows.

### 6. Rights
| Right | New? | Default roles | Allows |
|---|---|---|---|
| `time.punch.self` | new | employee | `POST /v1/me/punches`, `GET /v1/me/punch-status` |
| `time.shift.manage` | existing | HR admin | location policies, location groups, overrides, the `time.self_punch.*` settings |
| right that edits work locations today (T-0200) | existing | HR admin | fences |
| `time.punch.position.read` | new | HR admin only | raw coordinates of a punch |
| `time.device.manage` | new | HR admin | devices list, release, `time.device_binding.mode` |
Permission matrix test rows for every operation (QUALITY C).

## Slices (build in this order; one PR each; migration numbers given by claude-orch, main ends at 0069)

### S1 — server: fences, punch fields, location groups, policy kind (claude-backend; claude-db signs)
Migration A (expand only, works with the code before it):
- `work_locations` + `latitude numeric(9,6)`, `longitude numeric(9,6)`, `fence_radius_m integer` (all nullable, CHECK all
  or none, lat −90..90, lng −180..180, radius 50..2000), column UPDATE grant only.
- `time_punches.source` CHECK widened to `MANUAL | IMPORT | SELF_WEB | SELF_MOBILE`; new nullable columns
  `work_location_id` (composite FK), `location_verdict` (`INSIDE | OUTSIDE | NOT_CHECKED`, NULL = old rows read as
  NOT_CHECKED), `distance_m integer ≥ 0`, `accuracy_m integer ≥ 0`, `flags text[]` (CHECK subset of the three flags),
  `device_id uuid` (FK added in S3). INSERT grant on the new columns.
- `time_punch_positions` (tenant, punch_id FK ON DELETE CASCADE, latitude / longitude `numeric(8,5)`, `purge_after date`);
  RLS ENABLE + FORCE, `tenant_isolation`, SELECT / INSERT / DELETE grants (no UPDATE).
- `time_punch_location_groups` (name_ar, name_en unique per company, `separate_in_out boolean`, version) and
  `time_punch_location_group_items` (group FK CASCADE, work_location FK, `side IN | OUT | BOTH`; BOTH only when not
  separate; unique per group + location + side).
- `time_policies.kind` CHECK widened with `PUNCH_LOCATION`.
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
- [ ] Fence: radius 49 and 2001 refused 400; lat without lng refused; archived location never matches.
- [ ] Each of the 5 modes resolves and decides as the table in §2 (table-driven test, both channels, IN and OUT, separate
      in/out lists, no place today, no fenced location).
- [ ] Override beats order; removing it restores order; default row is `BLOCKED`; upgrade changes no behaviour.
- [ ] Distance tested against known points (e.g. two points 0.001° apart on a latitude near 24.7° N) with the `geo` crate,
      boundary `== radius` inside.
- [ ] Isolation tests for 4 new tables; permission matrix rows; audit events without coordinates.
- [ ] 0066 policies of other kinds unaffected (existing tests green).

### S2 — server: the self-punch itself + place of a shift (claude-backend)
Migration B: `time_shift_assignments.work_location_id` (nullable, composite FK) — the place of a shift (row A7, in part);
roster write accepts it. Company settings keys `time.self_punch.enabled` (bool, default false),
`time.self_punch.max_accuracy_m` (20–500, default 100).
Endpoints:
- `GET /v1/me/punch-status` → `{enabled, policy: {name, mode, channels}, next_direction, today: [punches with verdict],
  allowed_locations: [{id, name_ar, name_en, latitude, longitude, radius_m}], privacy_notice_acknowledged}`
- `POST /v1/me/punches` headers `Idempotency-Key`, `X-Device-Key` (phone); body
  `{direction, channel: "WEB" | "MOBILE", position: {latitude, longitude, accuracy_m, captured_at, mocked?}}` →
  201 `{punch: {id, punched_at, direction, verdict, location: {id, name}|null, distance_m, flags[]}}`;
  refusals 422 with `code` ∈ `SELF_PUNCH_OFF, SELF_PUNCH_BLOCKED, CHANNEL_NOT_ALLOWED, POSITION_REQUIRED, LOW_ACCURACY,
  STALE_POSITION, MOCKED_POSITION, OUTSIDE_FENCE, NO_PLACE_TODAY, NO_FENCED_LOCATION, DEVICE_NOT_BOUND,
  DEVICE_BOUND_TO_OTHER` and, for `OUTSIDE_FENCE`, `nearest: {name, distance_m}` (never coordinates of others).
- `POST /v1/me/privacy-notices/self-punch` (acknowledge, writes the consent ledger entry).
- Punch lists (`GET /v1/time/punches`, employee day view) gain `source`, `verdict`, `location`, `distance_m`, `flags`;
  `GET /v1/time/punches/{id}/position` → `{latitude, longitude, accuracy_m}` with `time.punch.position.read` and scope,
  404 when none kept or purged.
- Rate limit: 6 self-punch attempts per employee per minute (429).
Acceptance:
- [ ] Given policy `ANYWHERE` and a point 3 km from every fence, when he checks in, then 201 with flag `OUTSIDE_FENCE`,
      the nearest location and distance, and one `time_punch_positions` row with `purge_after` = today + 180.
- [ ] Given policy `ANY_COMPANY_LOCATION` and a point inside location X, then 201 `INSIDE` X and **no** position row.
- [ ] Every refusal code has a test; a refused punch writes no row.
- [ ] Same `Idempotency-Key` twice → one row, same answer. `punched_at` is server time; `captured_at` older than 120 s refused.
- [ ] `SCHEDULE`: place of the published assignment wins over the employee's work location; draft assignments ignored.
- [ ] Self-punch feeds the day computation, month sheet and payroll exactly like a manual punch (existing compute tests
      re-run with a `SELF_WEB` punch).
- [ ] Position endpoint: manager without the right → 403; HR with the right, other company → 404 (isolation).

### S3 — server: device binding (claude-backend; claude-security reviews)
Migration C: `time_devices` (employee, `key_hash bytea` unique per tenant among ACTIVE, platform, label ≤ 60, status
`ACTIVE | REPLACED | RELEASED`, bound_at, last_seen_on date, released_by, release_reason); FK `time_punches.device_id`;
built-in request type `time.device_binding` registered by the module's `ensure_setup` (no tenant row in the migration).
Setting `time.device_binding.mode` (`OFF | BLOCK_PUNCH | BLOCK_APP`, default OFF).
Endpoints: `GET /v1/me/devices` · `POST /v1/me/devices/binding-requests` `{label, platform}` + `X-Device-Key` ·
`DELETE /v1/me/devices/binding-requests/{id}` (withdraw) · `GET /v1/time/employees/{id}/devices` ·
`POST /v1/time/employees/{id}/devices/{device_id}/release` `{reason}`. A middleware on `/v1/me/*` applies `BLOCK_APP` for
requests that carry `X-Device-Key` (the app); requests without it (web) are not touched.
Acceptance:
- [ ] Mode switched on → first request binds; second employee with the same key → `DEVICE_BOUND_TO_OTHER`, no name in the body.
- [ ] Binding request runs the company chain (test with two different chains: no approver hard-coded); approve → new ACTIVE,
      old REPLACED; reject → unchanged; second open request → 409.
- [ ] `BLOCK_PUNCH` vs `BLOCK_APP` matrix test (read, request, punch × bound / unbound × app / web).
- [ ] Only the hash is stored (DB test reads the row); the key never appears in logs (log capture test).
- [ ] Release by HR is audited with the reason; the next app request binds again.

### S4 — server: retention + data map (claude-backend; claude-security reviews)
- Daily job (ADR-0010 queue) deletes `time_punch_positions` rows past `purge_after`; skips rows under a legal hold of the
  employee (spec ux/04 §4); audit event with counts only.
- Data-map rows of §4; DSR export includes punches and kept positions.
- [ ] Job test with a held and a non-held employee; restore-drill replay keeps the deletion (ADR-0013 A1.8 ledger).

### W1 — web: settings for HR (claude-web; claude-ux reviews)
- Settings → Attendance → **Punch places**: tab 1 "Locations" — each work location with fence state (set / not set), radius,
  "set fence": coordinates fields + **"use my current position"** (browser Geolocation API, no package) + radius field
  (metres, 50–2000). Map picker: **not in W1** (tile provider is an Owner question O1); a read-only small map comes after O1.
- Tab 2 "Location policies": the T-0237 policy list with the new kind — mode chosen as five radio cards with one sentence of
  effect each (Arabic copy in the slice brief from claude-ux), channels checkboxes (web box carries the "not bound to a
  device" note), location-group picker for `LOCATION_GROUP`, targets (all / units / employees / groups), order by drag;
  the last "applies to all" row labelled as the rule for new hires.
- Tab 3 "Location groups": name, "separate check-in and check-out places" switch, two lists or one, add all / remove.
- Tab 4 "Device binding": mode as three radio cards (off / block punches only / block the app), link to the approval chain
  of `time.device_binding` in the request designer.
- Company settings `time.self_punch.enabled`, `time.self_punch.max_accuracy_m` in the settings list.
Acceptance: every option of §2–§5 reachable on screen; RTL; keyboard and screen-reader labels (WCAG 2.2 AA); 409 / 400
codes turned into sentences; MSW mocks + component tests per tab.

### W2 — web: the employee's punch (claude-web; claude-ux reviews)
- Home / "my day": one large button naming the direction ("check in" / "check out"), today's punches with verdict chips,
  the policy name in one line. Hidden when `enabled = false` or the channel is not allowed (then one sentence why).
- First use: privacy notice dialog (what is read, what is kept, 180 days) → acknowledge → browser permission prompt.
- `navigator.geolocation.getCurrentPosition` with `enableHighAccuracy: true`, `timeout: 15000`, `maximumAge: 0`;
  each refusal code → a sentence with what to do (e.g. permission denied in the browser → how to allow it).
- `OUTSIDE_FENCE` in a restricted mode: shows the nearest allowed place and distance, and a link to a punch correction
  request (existing T-0237 flow) — the employee is never stuck.
Acceptance: Given policy ANYWHERE and no fence nearby, the punch is recorded and the chip says "outside the fence";
Given permission denied, no request is sent and the sentence explains; Playwright e2e with a mocked geolocation.

### W3 — web: HR views (claude-web; claude-ux reviews)
- Daily attendance and the employee day drawer: per punch source, direction, place name or "outside the fence (N m from
  X)", accuracy, flags; filter "outside the fence" and "mocked position". "Show position" button only with
  `time.punch.position.read`, showing coordinates as text + copy button (no external map link until O1).
- Employee file → attendance tab: effective punch policy (override / from order), "change for this employee", devices list
  with release (reason required).
Acceptance: a manager without the right sees verdicts but never the button; counts of outside-fence punches per day.

### M1 — phone app punch (claude-mobile, Phase 5; listed so the server is shaped for it now)
Libraries: `expo-location` (foreground permission only, `Accuracy.High`, read `coords.accuracy` and `mocked`),
`expo-secure-store` + `expo-crypto` (device key), `expo-device` (label), `react-native-maps` only after O1. Same screens as
W2 plus the binding-request screen (status: waiting / approved / rejected). No background location, ever.

## Files / areas locked (per slice; claim each when it starts)
- S1: `backend/migrations/<A>_punch_places.sql` (new), `backend/migrations/AREA.md`, `backend/crates/attendance/src/{punch_location/**,policies/**,punches.rs,lib.rs}`,
  `backend/crates/people/src/` (fence on work locations only), `backend/bins/api/src/routes/{people_file.rs,time_policies.rs,punch_places.rs (new),routes.rs}`,
  `backend/Cargo.toml` + `backend/crates/attendance/Cargo.toml` (`geo`), registries (`backend/crates/db/tests/common/mod.rs`,
  `tests/isolation/src/registry.rs`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`), `contracts/openapi.yaml`,
  `packages/api-client/src/**` (generated), `backend/crates/access/**` (new rights only).
- S2: `backend/migrations/<B>_self_punch.sql`, `backend/crates/attendance/src/{self_punch.rs (new),roster.rs,shifts.rs,compute.rs (read only unless a test needs a fixture)}`,
  `backend/crates/tenancy/src/settings.rs` (2 keys), `backend/bins/api/src/routes/{me_punch.rs (new),routes.rs}`, contract + client.
- S3: `backend/migrations/<C>_devices.sql`, `backend/crates/attendance/src/devices/**` (new), `backend/bins/api/src/{middleware device check,routes/me_devices.rs (new)}`,
  `backend/Cargo.toml` (`sha2` if not present), settings key, contract + client.
- S4: `backend/crates/attendance/src/retention.rs` (new), jobs registration, data-map seed file of the privacy center.
- W1/W3: `web/src/modules/time/punchPlaces/**` (new), `web/src/modules/people/file/attendance*` , `web/src/modules/settings/{settingsSections,settingsModel}.ts`,
  `web/src/mocks/punchPlacesHandlers.ts` (new), `packages/i18n/locales/{ar,en}/time.json`.
- W2: `web/src/modules/me/punch/**` (new), `web/src/modules/home/**` (one card), `web/src/mocks/mePunchHandlers.ts` (new), i18n `me.json`, `web/e2e/self-punch.spec.ts` (new).
- This card file: claude-ux.

## Not in this card (stated, not forgotten)
- Punch machines and the Open API source (roadmap A9, device-model question #191).
- Selfie / face check (none in the reference; would be biometric = sensitive data under PDPL; IDEAS.md if ever).
- Offline punches; background tracking (never); punch reminders (T-0173).
- A map with tiles (Owner O1).

## Open questions for the Owner (short)
- **O1 Map tiles.** A map needs a tile provider; free public tiles forbid heavy use and send positions abroad. Options:
  (a) no map for now — coordinates + "use my position" (recommended for W1–W3); (b) a paid provider; (c) host our own tiles
  in the Saudi region (infra cost). Blocks only the map, nothing else.
- **O2 Web punch for the pilot.** May an employee check in from the browser (needed until the phone app, Phase 5)? Recommended:
  yes, per policy, off by default.
- **O3 180 days** for the coordinates of outside-fence punches (inside-fence punches keep none). Recommended: yes; claude-research
  confirms the legal basis under PDPL before S1 merges.

## Decided here (record; claude-orch may overrule)
Default policy BLOCKED; new policy channels MOBILE only; radius 50–2000 default 150; accuracy gate 100 m; position older than
120 s refused; server time is the punch time; one phone per employee, approval replaces the old; binding does not touch web
sessions; coordinates rounded to 1 m and kept only outside a fence; new rights `time.punch.self`, `time.punch.position.read`,
`time.device.manage`.

## PDPL note (O3)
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

## Evidence
- Card only, no code. Reading list: main 9a99a689 — `backend/migrations/{0019,0033,0046,0066,0067,0068}`,
  `backend/crates/attendance/src/{punches.rs,policies/**,corrections.rs}`, `backend/bins/api/src/routes/people_file.rs`,
  T-0237 card, spec ux/04, `phases/ROADMAP_CORE_HR.md` (rows A7, A9, A10); private reference notes (see Sources).
- PR and merge SHA: see Log.

## Log
- 2026-12-21 claude-ux: card written on claude-orch's brief (worktree `.claude/worktrees/ux-T0242`, from main 9a99a689).
