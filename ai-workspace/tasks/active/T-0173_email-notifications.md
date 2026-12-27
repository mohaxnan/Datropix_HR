# T-0173 — Notifications also arrive by email

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests slice 3 (row 9) |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (texts, S0) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1 + S2, claimed 2026-12-26; S0 done by claude-ux); claude-web (S4 + S5) |
| Status | ACTIVE — S0 done (PR #591); S1 merged (PR #727, migration 0092); **S2 in review** (claude-backend, PR #752, branch task/T-0173-s2-outbox, migration 0095); **S4 (settings page, no log) + S5 (my choices) web in review** (claude-web, PR #746); D1 decided by orch 2026-12-26 (ADR-0010 amendment) |
| Priority | P1 |
| Depends on | S1–S5: nothing open. T-0151 is **no longer needed**: a notice goes to a member (a login), and every member has a verified login e-mail (`users.email`, migration 0002 + Keycloak invite accept, 0012). Owner answer Q1 (below) only decides which server sends in production; the build uses plain SMTP and the local catcher. S6 waits for Owner Q2. |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · **claude-security on S1 and S2** (secret, outbound connection to a company-given host, PII in mail) |
| Branch | task/T-0173-<slice>, for example task/T-0173-s1-mail-settings |
| Created / Started / Done | 2026-12-15 / 2026-12-26 (S1) / — |

## Goal
A manager learns by email that something waits for him, opens the link, signs in and decides. The email itself gives
nothing private away.

## What exists today (read at origin/main 2bc6a78e, migrations up to 0069)
- `alerts` crate (T-0130): `notify(tx, Notice, recipients)` writes one `notifications` row per recipient
  **membership** in the producer's own transaction (migration 0028). Rows hold a kind code, an entity reference, closed
  params (codes, dates, small integers) and a `dedupe_key` UNIQUE per recipient. No text is stored; the web writes the
  sentence. 57 kinds (`alerts::kinds::NotificationKind`). The crate doc says "Delivery is in-app only".
- Company settings live in `tenancy::settings` (keys such as `alerts.disabled_kinds`, `general.default_language`,
  `display.calendar`); the settings hub (`settingshub`) lists sections.
- `secrets` crate (T-0109): `put_secret / get_secret / revoke_secret(tenant, name)` sealed with the tenant key, audited
  without the value. This is where a company SMTP password goes.
- `jobs` crate (ADR-0010): job queue, per-tenant cron schedules (`upsert_schedule`, used by tasks, today, attendance),
  outbox events. External writes run **at most once automatically** (ADR-0010 "External writes are never
  auto-retried"; see D1).
- The login e-mail is in the platform table `users` (not tenant-owned, no RLS). The app roles cannot read it today; no
  tenant-side function returns a member's e-mail.
- No server-side language per person: the web keeps the UI language in the browser. `general.default_language`
  exists per company.
- Local demo already runs **Mailpit** (`infra/docker/demo/compose.yml`, service `mail`, SMTP 1025, web UI on
  `DEMO_MAIL_PORT`) for Keycloak's verify / reset mails. No Rust mail library is in the graph.
- Web: `web/src/modules/notifications/**` (bell, page, `AlertSettingsPage.tsx`), `web/src/modules/settings/**`.

## Rules (all slices)
- **E1 No private data in any email.** Subject and body hold only: the company display name, the kind of notice as a
  fixed label, a count, the link, and fixed help text. Never a person's name, an amount, a reason, a date of a person,
  an identity number, a document name, or anything from `params` except the count. Test: every kind × language ×
  (single, grouped, digest) rendered with marker strings in names, params and entity data; none appears (acceptance).
- **E2 Who receives.** Only a member who is ACTIVE in that company at send time (the door in S1 returns nothing
  otherwise → `SKIPPED`, reason `NOT_ACTIVE`). One email per notification at most (`UNIQUE (tenant_id,
  notification_id)` on the outbox items), also after a worker restart.
- **E3 Company chooses kinds, the person mutes optional ones.** Kinds that can go by email (S1 list):
  `APPROVAL_WAITING`, `APPROVAL_REMINDER` (both **mandatory** for the person when the company has them on: an approver
  cannot silence his own queue), `REQUEST_APPROVED`, `REQUEST_REJECTED`, `LETTER_READY`, `PAYSLIP_AVAILABLE`,
  `TASK_DUE_TODAY`, `TASK_OVERDUE`, `DOCUMENT_EXPIRING` (optional). Any other kind stays in-app only until a card adds
  it to the list. The in-app notice is never affected by email choices.
- **E4 Language.** The person's own choice (`email_preferences.language`), else the company's
  `general.default_language`. Every mail is `multipart/alternative`: plain text + HTML (`dir="rtl"` for Arabic).
- **E5 Grouping.** INSTANT mode: the collector runs every minute and puts every new notice of one person into ONE
  email with counts per kind ("3 approvals wait for you"). DAILY / WEEKLY digest (S3): one email at the company's
  digest hour (Asia/Riyadh) with the counts since the last digest. OFF: no email (mandatory kinds still go, E3).
- **E6 Link.** `<WEB_ORIGIN>/open/notifications/<notification_id>?company=<tenant_id>` (one notice) or
  `<WEB_ORIGIN>/notifications?company=<tenant_id>` (grouped). No token in the link: signed out → sign-in → the page.
  A member of several companies lands in the right one. Ids are not personal data.
- **E7 Sending never blocks the in-app notice or the producer.** The producer's transaction is unchanged; email is
  read from `notifications` afterwards (S2 collector).
- **E8 Secrets.** The company SMTP password is written only through `secrets::put_secret` (name
  `alerts.smtp.password`), never returned by any endpoint (`password_set: true|false` only), never logged, never in an
  audit `before/after`, never in a job payload. Test greps API bodies, audit rows and captured logs for a marker
  password.
- **E9 Outbound connection safety (company SMTP).** The worker connects only to the host the company saved, on ports
  25 / 465 / 587 / 2525, and refuses (`smtp.host` FORBIDDEN_ADDRESS) when the name resolves to a loopback, private,
  link-local, CGNAT or metadata address (checked again at every connect, not only on save). TLS is required
  (STARTTLS or implicit TLS) with certificate checks; plain SMTP only when the environment says
  `MAIL_ALLOW_PLAINTEXT=true` (local demo with Mailpit). claude-security signs this rule.
- **E10 Delivery results** (S2, within ADR-0010 per D1):
  - Accepted (`250` after the message body) → `SENT`, `sent_at`, Message-ID kept.
  - Refused **before** the message body was sent (connect, TLS, a `4xx` reply to MAIL / RCPT / DATA) → the message
    was not accepted, so it is tried again: 1 min, 5 min, 30 min, 2 h, 6 h, then `FAILED` (`last_result` code).
  - A `5xx` reply to RCPT → `FAILED` + the address is suppressed (`email_suppressions`, reason `PERMANENT_REFUSAL`);
    later mails to that member are `SUPPRESSED` until HR clears it or the login e-mail changes.
  - A `5xx` reply to AUTH (wrong password) → `FAILED`, company sending paused (`transport_state = AUTH_FAILED`),
    no more connects until HR saves the settings again.
  - Connection lost **after** the message body was sent and before the reply → `OUTCOME_UNKNOWN`: never retried
    automatically; the log says "may have been sent"; HR may press "send again" (a new row with `resent_from`).
  - After the last failure of a run of failures: ONE in-app notice to holders of `alerts.email.manage`
    (new kind `EMAIL_DELIVERY_FAILING`, `once_per` = the Saudi date, so at most one a day).
- **E11 Headers.** `Auto-Submitted: auto-generated` (RFC 3834), `Message-ID: <outbox id>@<sender domain>` (a resend
  gets a new id), `Content-Language`. No tracking pixel, no external images, no open tracking.

## Decisions needed before building (not the Owner's unless marked)
- **D1 (orch) — retries vs ADR-0010.** WARNING: CONFLICT DETECTED. This card (and the brief) asks for automatic
  retries; ADR-0010 says an external write runs at most once automatically. Recommended reading, to be written into
  ADR-0010 by orch: "a write the external system **refused before receiving the content** did not happen and may be
  retried automatically; a write whose outcome is unknown is never retried automatically". E10 follows that reading.
  Until orch decides, S2 ships with retries OFF (first failure = `FAILED`, HR "send again"), and turning them on is
  one constant.
  **DECIDED by orch 2026-12-26:** the recommended reading. A write the external system refused before receiving the
  content did not happen and may be retried automatically; a write whose outcome is unknown is never retried
  automatically. Applies to S2 (E10 retries ON per this reading); ADR-0010 is updated by orch in a separate change.
  **Q1 (orch, 2026-12-26):** for now sending uses the company's own server only; `transport = PLATFORM` answers
  NOT_AVAILABLE (as built in S1).
- **Q1 (Owner, external account) — who sends in production.** Recommended: **the company's own mail server**
  (Microsoft 365 / Google Workspace / its host's SMTP submission on 587, a mailbox such as
  `hr-notices@<company domain>`), entered in the S4 settings page. Costs us nothing, mail comes from the company's own
  domain (trusted by its staff, its own SPF / DKIM), and no new paid service (CONSTRAINTS §4). A shared platform
  sender (a product domain on a paid sending service) only when we sell to companies without their own server: later,
  with the cloud account (STATUS #17), as a new card. Whether that service exists in the Saudi region is
  **UNVERIFIED**.
- **Q2 (Owner, external account) — late bounces.** A mail accepted by the company's server can still bounce later
  (the mailbox is full or gone). Reading those needs a mailbox the system logs into (IMAP) or a provider webhook.
  Recommended: **not now**. S2 handles refusals during sending (E10) and HR can mark an address bad by hand; S6 is
  written only if the Owner wants late bounces read.
- **Q3 (counsel, existing)** — personal data by email or outside the Kingdom: E1 keeps the text free of personal
  data, which is the safe default; counsel confirms.

## Slices (each slice = one PR, one agent session; server first, then web)

### S0 — texts (claude-ux), can run beside S1
- Arabic and English of: the subject and one line per kind in E3, singular / plural / count forms; the grouped mail;
  the daily and weekly digest; the test mail; the footer ("You receive this because …; change it at <link>"); the
  in-app notice `EMAIL_DELIVERY_FAILING`; the settings page, the log page and the person's choices page.
  Output: `ai-workspace/specs/ux/` page + the i18n keys list. No names, amounts or reasons in any line (E1).

### S1 — server: mail settings, the person's choices, a test mail (claude-db → claude-backend)
- **Migration** (next number, reserved by orch):
  - `email_preferences (tenant_id, membership_id, language text NULL CHECK (language IN ('AR','EN')),
    mode text NOT NULL DEFAULT 'INSTANT' CHECK (mode IN ('INSTANT','DAILY','WEEKLY','OFF')),
    muted_kinds text[] NOT NULL DEFAULT '{}' CHECK (cardinality(muted_kinds) <= 20), updated_at timestamptz,
    PRIMARY KEY (tenant_id, membership_id))`. No row = defaults.
  - `email_transports (tenant_id PRIMARY KEY, host text CHECK (char_length(host) BETWEEN 1 AND 253),
    port integer CHECK (port IN (25,465,587,2525)), security text CHECK (security IN ('STARTTLS','TLS')),
    username text CHECK (char_length(username) <= 254), from_address text CHECK (char_length(from_address) <= 254),
    from_name_ar text CHECK (char_length(from_name_ar) <= 100), from_name_en text CHECK (… <= 100),
    reply_to text NULL, transport_state text NOT NULL DEFAULT 'UNTESTED'
    CHECK (transport_state IN ('UNTESTED','OK','AUTH_FAILED','UNREACHABLE')), verified_at timestamptz,
    updated_at timestamptz)`. The password is NOT here (E8).
  - Both tables: RLS by `tenant_id`, isolation rows in `backend/crates/db/tests/isolation.rs`. Grants: app_user
    SELECT / INSERT / UPDATE on the columns above; app_worker SELECT + UPDATE (`transport_state`, `verified_at`).
  - Door `alerts_member_email(p_membership_id uuid) RETURNS text`, SECURITY DEFINER, owner `app_definer`, EXECUTE to
    **app_worker only**: the lower-cased `users.email` of an ACTIVE membership of the CURRENT tenant
    (`app.tenant_id` setting) whose user is active; NULL otherwise. Same pattern and tests as the 0012 doors.
  - Permission catalog rows: `alerts.email.manage` ("Configure the company's email sending and read its log",
    HR_ADMIN). The person's own choices use the existing `alerts.notification.read_own`.
- **Company settings** (`tenancy::settings`, audited by tenancy like the other keys): `alerts.email.enabled` (bool,
  default false), `alerts.email.kinds` (list from E3, default all of them), `alerts.email.transport` (`COMPANY` |
  `PLATFORM`; `PLATFORM` is refused with `NOT_AVAILABLE` unless the environment has a platform sender, see env below),
  `alerts.email.digest_hour` (0–23, default 7), `alerts.email.weekly_day` (0–6, default 0 = Sunday).
- **Environment** (`.env.example` the same day): `MAIL_PLATFORM_SMTP_HOST`, `MAIL_PLATFORM_SMTP_PORT`,
  `MAIL_PLATFORM_SMTP_SECURITY`, `MAIL_PLATFORM_SMTP_USERNAME`, `MAIL_PLATFORM_FROM` (all optional; empty = no platform
  sender), the password from the secret store of the environment (never a plain env value in staging / production),
  `MAIL_ALLOW_PLAINTEXT` (default false; true only in the demo compose, pointing at Mailpit).
- **Endpoints** (contract first in `contracts/openapi.yaml`, client regenerated):
  - `GET /v1/alerts/email/settings` (`alerts.email.manage`) → `{enabled, transport, smtp: {host, port, security,
    username, from_address, from_name_ar, from_name_en, reply_to, password_set, transport_state, verified_at} | null,
    kinds: [{kind, enabled, mandatory}], digest_hour, weekly_day, platform_sender_available}`.
  - `PUT /v1/alerts/email/settings` — same shape; `smtp.password` write-only (absent = keep; a new value replaces the
    secret). Errors: `smtp.host` FORBIDDEN_ADDRESS (E9), `smtp.port` NOT_ALLOWED, `smtp.from_address` INVALID,
    `kinds` UNKNOWN_KIND. Saving the server resets `transport_state` to `UNTESTED`. Audited (`alerts.email.settings`,
    password never in before/after).
  - `POST /v1/alerts/email/test` (`alerts.email.manage`) → `202 {outbox_id}`: a test mail to the CALLER's own login
    address, through the worker (so only the worker reads addresses and connects out). At most 5 an hour per company
    (429). Its result appears in the log (S2) and sets `transport_state`.
  - `GET /v1/me/email-preferences` → `{language, mode, muted_kinds, kinds: [{kind, mandatory, company_enabled}]}`;
    `PUT /v1/me/email-preferences` — muting a mandatory kind → 422 `muted_kinds` MANDATORY_KIND.
- **Mail building** (`alerts::email` module): the closed catalog of S0 texts in Rust (ar / en), rendered with
  **minijinja** (auto-escape on for HTML: the company display name is tenant text) into plain text + HTML; the
  message built and sent with **lettre** (`AsyncSmtpTransport<Tokio1Executor>`, rustls with the ring provider, the same
  TLS stack as sqlx). A port `MailTransport` (trait) so tests use a recording fake; the lettre impl lives in
  `alerts::email::smtp`. The test mail job is the first user.
- **Ready libraries** (list in the PR, CONSTRAINTS §4 "small utility crates"): `lettre` 0.11.26, MIT, default features
  off + `builder`, `smtp-transport`, `tokio1-rustls`, `ring`, `webpki-roots` (feature names checked at build);
  `minijinja` 3.1.0, Apache-2.0. Both licenses are on the `.github/cargo-deny/deny.toml` allow-list. No own SMTP,
  MIME, header-encoding or HTML-escaping code. Versions read at crates.io 2026-12-21.
- **Tests**: E1 marker test (all kinds × ar/en × single/grouped/test); E8 marker password; E9 address refusal
  (127.0.0.1, 10.x, 169.254.169.254, a name resolving to them, IPv6 `::1`); `PUT` validation; mandatory kind refusal;
  the door returns NULL for a suspended member, another company's member, an inactive user (DB test); isolation rows;
  permission matrix rows (`backend/bins/api/tests/permission_matrix.rs`).
- **Acceptance**: on the demo, HR saves the Mailpit server and presses test: the mail appears in Mailpit, in the
  caller's language, plain text + HTML, with no personal data; `GET` never shows the password.
- **File locks**: `backend/migrations/<S1 number>`, `backend/crates/alerts/**`, `backend/crates/tenancy/src/settings.rs`
  (new keys only), `backend/bins/api/src/routes/alerts.rs`, `backend/bins/api/src/main.rs` (wiring only),
  `backend/bins/worker/src/**` (test-mail job wiring, config), `backend/Cargo.toml` + `backend/crates/alerts/Cargo.toml`
  (two dependencies), `backend/bins/api/tests/permission_matrix.rs`, `backend/crates/db/tests/isolation.rs`,
  `contracts/openapi.yaml`, `packages/api-client/src/**`, `.env.example`, `infra/docker/demo/compose.yml` (env for
  the worker → Mailpit only).

### S2 — server: the outbox, sending, the log (claude-db → claude-backend)
- **Migration** (next number):
  - `email_outbox (tenant_id, id uuid, membership_id uuid NOT NULL, purpose text CHECK (purpose IN
    ('NOTICE','DIGEST','TEST')), kind_counts jsonb NOT NULL CHECK (jsonb_typeof(kind_counts) = 'object' AND
    octet_length(kind_counts::text) <= 1024), language text CHECK (language IN ('AR','EN')),
    status text NOT NULL DEFAULT 'QUEUED' CHECK (status IN ('QUEUED','SENDING','SENT','FAILED','OUTCOME_UNKNOWN',
    'SKIPPED','SUPPRESSED')), attempts smallint NOT NULL DEFAULT 0, next_attempt_at timestamptz,
    last_result text CHECK (last_result ~ '^[A-Z0-9_]{1,40}$'), smtp_code smallint, resent_from uuid NULL,
    created_at, sent_at)`. No address, no subject, no body is stored (they are rebuilt from codes; E1).
  - `email_outbox_items (tenant_id, outbox_id, notification_id, PRIMARY KEY (tenant_id, notification_id))` — the
    once-per-notice guarantee (E2).
  - `email_suppressions (tenant_id, membership_id, address_sha256 bytea CHECK (octet_length(address_sha256) = 32),
    reason text CHECK (reason IN ('PERMANENT_REFUSAL','HR_MARKED')), created_at, cleared_at, cleared_by_membership_id)`;
    a suppression applies while the member's current address hashes the same (a new login e-mail lifts it).
  - RLS + isolation rows for all three. Worker grants for status changes; app_user SELECT (log) and INSERT (resend).
- **Jobs** (registered in `bins/worker`, handlers in `alerts`):
  - `alerts.email.collect` — per-company cron every minute, created by `alerts::email::ensure_setup` when
    `alerts.email.enabled` turns true and disabled when false (`jobs::upsert_schedule` / `disable_schedule`, as
    `tasks::daily` does). Reads notifications newer than its cursor whose kind is on (company list, E3) and not yet in
    `email_outbox_items`, groups them per member (E5, INSTANT members only; DAILY / WEEKLY members wait for S3; OFF
    members get only mandatory kinds), writes the outbox row + items in one transaction, enqueues
    `alerts.email.deliver` per row. Idempotent by the items key.
  - `alerts.email.deliver` — reads the address through the door (E2), checks suppression, builds the mail, sends with
    the lettre connection in steps (`AsyncSmtpConnection`: MAIL, RCPT, DATA through `command`, then `message`), so the
    state of E10 is known exactly; writes the result. Internal retries per E10/D1 are new jobs with `run_at`.
- **Endpoints**:
  - `GET /v1/alerts/email/log?status=&purpose=&from=&to=&cursor=` (`alerts.email.manage`) → `{items: [{id, recipient:
    {membership_id, name (read live, like the bell)}, purpose, kind_counts, status, attempts, last_result, smtp_code,
    created_at, sent_at, resent_from}], next_cursor}`.
  - `POST /v1/alerts/email/log/{id}/resend` — only `FAILED` / `OUTCOME_UNKNOWN`; new row, `resent_from`; audited;
    409 `status` NOT_RESENDABLE otherwise.
  - `GET /v1/alerts/email/summary` → `{members, members_off, suppressed, last_24h: {sent, failed, unknown}}`.
  - `GET /v1/alerts/email/suppressions`, `POST /v1/alerts/email/suppressions` (`{membership_id}`, HR_MARKED),
    `DELETE /v1/alerts/email/suppressions/{membership_id}` (clears; audited). Another company's ids → 404.
- **Tests**: once per notice after a simulated worker crash between collect and deliver; E10 table-driven with the
  fake transport (each SMTP phase × reply class → status, retry or not, suppression, pause); a member who left →
  `SKIPPED`; ten approvals in one minute → one mail with count 10; the in-app notice exists when the server is down;
  isolation rows; another company's outbox id → 404.
- **Acceptance**: card steps 2–4 through the API on the demo with Mailpit (stop Mailpit for step 4).
- **File locks**: `backend/migrations/<S2 number>`, `backend/crates/alerts/**`, `backend/bins/worker/src/**`,
  `backend/bins/api/src/routes/alerts.rs`, `backend/crates/db/tests/isolation.rs`, `contracts/openapi.yaml`,
  `packages/api-client/src/**`.

### S3 — server: daily and weekly digest (claude-backend)
- `alerts.email.digest` per-company cron at `digest_hour` (and `weekly_day` for WEEKLY members), +03:00. One mail
  per DAILY / WEEKLY member with the counts of every email-enabled kind since his last digest (outbox `purpose =
  DIGEST`, items link every notification, so none is mailed twice and none is lost when the mode changes).
- Changing the mode from DAILY to INSTANT: the waiting notices go in the next collect run (test).
- No migration expected (purpose `DIGEST` exists from S2). Tests: digest window, mode change, a member who left.
- **File locks**: `backend/crates/alerts/**`, `backend/bins/worker/src/**` (wiring).

### S4 — web: company email settings and the log (claude-web)
- Settings hub section "البريد الإلكتروني / Email" (`settingsSections.ts`): on / off; server fields (host, port,
  security, user, password field that never shows a value, from address, display names ar / en, reply-to); "Send me
  a test" with the result; kinds list with mandatory marks; digest hour and day; state badge (`transport_state`).
- Log page: filters, status chips, "may have been sent" wording for `OUTCOME_UNKNOWN`, "send again", suppressed
  members list with "clear" and "mark as bad". Summary line: how many people get no mail and why.
- **File locks**: `web/src/modules/notifications/**`, `web/src/modules/settings/**` (one section entry),
  `web/src/mocks/` handlers for alerts, the notifications and settings i18n files.
- **Acceptance**: card steps 1 and 4 on the demo; ar / en; phone width; loading / empty / error / permission states;
  mocks answer like the server (same codes).

### S5 — web: my email choices (claude-web)
- Under the person's own menu: language of mails, INSTANT / DAILY / WEEKLY / OFF, mute per optional kind (mandatory
  ones shown locked with the reason), a line that the in-app bell is unchanged.
- The `/open/notifications/:id` route: signed out → sign-in → the notice's target in the right company (E6).
- **File locks**: `web/src/modules/notifications/**`, `web/src/modules/me/**` (one link), the router file that
  registers routes (one route), mocks, i18n files.
- **Acceptance**: card step 3 (link signed out) and the mute part of step 4.

### S6 — later, only if the Owner answers Q2 "yes": late bounces
- A bounce mailbox or provider webhook marks addresses `PERMANENT_REFUSAL` after the fact. Not carded further now.

## Out (do NOT do here)
SMS and messaging apps; approving from the email; marketing messages; a paid mail service; birthday / anniversary /
new-joiner mails and punch reminders (they need new notification kinds first: a line for after T-0242 and the people
events); email attachments (payslip PDF by mail: never, E1); open / click tracking.

## How an HR person tries it (invented data only)
1. Enter the mail server and send yourself a test.
2. Submit a leave request: the manager's mailbox gets one email without the employee's name.
3. Open the link signed out: you sign in and land on that request.
4. Mute one kind: it stops. Turn the mail server off: the log shows the failure, and the in-app notice still arrives.

## States and error cases
- Member without a usable address (suppressed): in-app only; HR sees how many people this affects (summary).
- Wrong password or server down: retries per E10 (after D1), then one notice to HR a day.
- Person has left: nothing is sent (`SKIPPED`).
- Many approvals at once: one email with the count.
- Connection lost during sending: "may have been sent", never sent twice by the system.

## To check at the official source
- Sending personal data by email or outside the Kingdom: privacy law, counsel confirms (Q3). The minimal text is
  the safe default.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] A test renders every email with marked private values and proves none of them appears (S1, S2, S3).
- [ ] The mail password is never returned by the API, logged or audited (S1).
- [ ] One event is queued once per person, also after a worker restart; a possible repeat after a lost connection is
      shown in the log (S2).
- [ ] The worker never connects to an internal address given as the company's mail server (S1, claude-security).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the
      module README is updated (`alerts` README: "Delivery is in-app only" is replaced).

## Evidence (filled by owner before moving to review/)
- S0 (claude-ux, 2026-12-21): templates rendered with the minijinja 3.1.0 Python binding (same engine), 894 renders
  (every kind × ar/en × one / several / several kinds / daily / weekly / test × INSTANT / OFF × counts 1–102), 0 errors;
  Arabic plural categories checked 1–111. Output: `specs/ux/17-email-notifications.md`, `specs/ux/email-templates/`.
- S1 (claude-backend, 2026-12-26, PR #727, branch `task/T-0173-s1-mail-settings`, migration `0092_email_settings.sql`,
  SQL sha256 with comments + blank lines stripped `2b4276299123164d4b0ca65009eaa15a514686f6d851ec8bbd11247c2b886c38`):
  - Test command + result: CI only (no local cargo, machine limits). `alerts` unit tests (E1 render matrix > 1 000
    renders, E9 address table incl. 169.254.169.254 / 10.x / ::1 / mapped / NAT64 / 6to4 and names resolving to
    loopback, result codes + retry rule, password never in Debug), `alerts/tests/email_db.rs` (door: other company,
    pre-hire, suspended, disabled user → NULL, app_user → 42501; GET body + audit rows never hold the marker password;
    field codes; FORBIDDEN_ADDRESS; preferences + MANDATORY_KIND; test mail via worker + recording fake → OK /
    AUTH_FAILED / 429), permission matrix rows, isolation registry + FK probe, db TENANT_TABLES 135, restore-drill seed.
    CI at hand-in (head 56ebe0ad): every check green except `rust` (+ ci-gate) = ONLY `db` `versions_are_a_gapless_sequence_from_one`
    (0091 / #723 not merged, expected). alerts unit + email_db, api (permission_matrix, …), access, approvals, attendance, audit,
    custody passed; cargo stops at the failing `db` binary, so the crates after it (discipline … tenancy, settingshub, worker)
    run only once #723 merges.
  - Contract lint 0 problems; client regenerated (openapi-typescript 7.13.0, generator logic of contracts/tools).
  - Libraries: `lettre` 0.11.26 (MIT; features builder, smtp-transport, tokio1-rustls, ring, webpki-roots),
    `minijinja` 3.1.0 (Apache-2.0; builtins, macros, multi_template).
  - Not verified: the demo acceptance (needs the devops issue 2026-12-26_t0173-demo-mail-plaintext); a log-capture test
    for the marker password (no log field ever carries it).
- S1 deviations from the card text, on purpose: (1) both tables carry `id uuid PRIMARY KEY` + `UNIQUE (tenant_id, id)`
  (catalog rule), the natural key is a named UNIQUE; (2) `email_transports` also has `password_set` and the test
  counter window (`test_window_start`, `test_count`); (3) validation answers 400 VALIDATION_FAILED with field codes,
  not 422; (4) no `MAIL_PLATFORM_*` env: PLATFORM is always NOT_AVAILABLE; (5) the `alerts.email.*` keys live in the
  hidden COMPANY group of `tenancy::settings`, written only through `alerts.email.manage`, audited per key; (6) the door
  also returns NULL for a pre-hire membership (0090); (7) the Mailpit port is NOT published by this PR (the demo
  static test pins 4 ports): devops issue; (8) lock extensions: `bins/api/src/{config.rs,routes.rs,openapi.rs}`,
  `bins/worker/Cargo.toml`, `crates/db/tests/common/mod.rs`, `crates/db/SYSTEM_FUNCTIONS.md`, `migrations/AREA.md`,
  `tests/isolation/src/registry.rs`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`.
- Screenshots / logs: none (server slice).
- S2 (claude-backend, 2026-12-26, PR #752, branch `task/T-0173-s2-outbox`, migration `0095_email_outbox.sql`,
  SQL sha256 with comments + blank lines stripped `c64dda2e591452263c0a4fd5ebddb143e0d8e9ee484af629016e10f475ce3413`):
  - Test command + result: CI only (no local cargo, machine limits). New `alerts/tests/email_outbox_db.rs`: E1 marker
    test from real notification rows (params, entity, employee, dedupe key, recipient address never in subject / text /
    HTML; links hold only company + notification ids, E6); ten approvals -> one mail with count 10, a second person his
    own; restart (second collect adds nothing, duplicate job sends once, lost job re-queued once, stale SENDING ->
    OUTCOME_UNKNOWN WORKER_STOPPED, never sent again); E10 table (12 outcomes: state, code, SMTP code, retry wait); D1 to
    the sixth attempt -> FAILED; RCPT 550 -> FAILED + suppression -> next mail SUPPRESSED -> HR clears -> mailed; HR mark
    (idempotent) + 404; AUTH 535 -> FAILED + pause (collector and queued rows stop) -> resave -> resumes; who gets which
    mail (OFF / muted / DAILY / company-off kind / non-mail kind / NOT_ACTIVE / before `since`); log list, filters,
    paging, resend once (409 NOT_RESENDABLE / ALREADY_RESENT, 404), summary, staff 403; another company sees and changes
    nothing; the collector schedule follows the on switch. Unit tests in outbox / collect / deliver / log. Permission
    matrix rows, db `TENANT_TABLES` 138 + platform seed rows, isolation registry 3 tables + 5 FK probes, restore-drill seed.
    CI at hand-in: see the PR (gapless `db` test red until 0093-0095 merge, expected).
  - Contract lint 0 problems; client regenerated (`node contracts/tools/src/cli.mjs generate`, openapi-typescript 7.13.0).
  - Libraries: none new (lettre 0.11.26 and minijinja 3.1.0 from S1; SHA-256 by Postgres `sha256()`).
- S2 deviations from the card text, on purpose: (1) all three tables carry `id uuid PRIMARY KEY` + `UNIQUE (tenant_id, id)`
  (catalog rule); the once-per-notice key is the named UNIQUE `email_outbox_items_once`; (2) extra columns
  `email_outbox.notification_id` (the one-notice link, E6) and `sending_since` (stale-send sweep); (3) HR_MARKED has no
  address hash (the api never reads addresses) and applies whatever the address; (4) app_user INSERT on
  `email_outbox_items` only so the isolation suites' positive control and FK probes run for both roles (user_invites
  precedent); suppressions: worker INSERT only (ON CONFLICT DO NOTHING), clearing by app_user; (5) the log answers the
  project page shape `{items, page: {has_more, next_cursor}}` with `limit`; recipient `{membership_id, employee}` (the
  bell's employee object, read live) instead of `name`; `kind_counts` as `[{kind, count}]`; (6) resend only once per
  mail and never for a TEST mail; (7) the collector skips while the company is paused, mails only notices of the last
  24 h, and starts at the moment e-mail was switched on (`since` in the schedule payload); a `SENDING` row older than
  15 min -> OUTCOME_UNKNOWN WORKER_STOPPED, a `QUEUED` row 10 min overdue gets a new job; (8) the S1 job kind
  `alerts.email.test` is gone: the test mail is an outbox row (purpose TEST) sent by `alerts.email.deliver`; (9) saving
  the same server again lifts an AUTH_FAILED pause; (10) lock extensions (same files as S1): `bins/api/src/routes.rs`,
  `bins/api/tests/permission_matrix.rs`, `crates/db/tests/common/mod.rs`, `migrations/AREA.md`,
  `tests/isolation/src/{registry.rs,fixture.rs}`, `tests/isolation/tests/sql_layer.rs`,
  `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, ADR-0010 (amendment by orch decision).
- S2 NOT done: the in-app `EMAIL_DELIVERY_FAILING` notice of E10 (a new notification kind changes the web model and i18n,
  outside this lock) -> orch decides (S4 or a follow-up); DIGEST rows render as notice mails until S3; demo acceptance with
  Mailpit (devops issue of S1 still open); a log-capture test (s727-2).
- S3 (claude-backend, 2026-12-26, branch `task/T-0173-s3-digest` on top of S2 / PR #752, **no migration**):
  - New `alerts::email::digest`: job `alerts.email.digest` (per-company schedule every 15 min, created / disabled with
    the collector by `ensure_setup`; a company switched on before S3 gets it from the collector). A run finds the last
    digest time (`digest_hour`:00, on `weekly_day` for WEEKLY) in the company's `general.timezone` (jiff, bundled tz
    database; unknown id = Asia/Riyadh) and builds, per DAILY / WEEKLY member, ONE outbox row `purpose = DIGEST` with the
    counts of the not-yet-mailed notices created before that time (window reaches two periods back for stragglers).
    One per member and period: items UNIQUE + no second non-resend DIGEST row created after the period's time. Empty
    period = no row, no mail. Mode, muted kinds and company kinds read at build time; same lock as the collector.
  - Collector: DAILY / WEEKLY members now get the mandatory kinds at once (E3), optional ones wait for the digest.
  - Delivery: a DIGEST row renders as the digest of the member's period (S0 templates, ar / en, list link only), same
    E2 / E10 / D1 path; `OUTCOME_UNKNOWN` never sent again.
  - Tests (CI only, no local cargo): unit — digest time in Riyadh / London (DST) / unknown zone, weekly day, windows,
    muted / mandatory, mail shape per purpose + mode, collector modes; DB (`alerts/tests/email_outbox_db.rs`) —
    `one_digest_per_member_and_period` (daily + weekly counts, approval at once, re-run and late notice add nothing,
    next period mails the straggler, subject / link per period, marker values absent, SENT once),
    `the_digest_follows_the_choices_at_build_time` (muted, OFF, back to INSTANT -> next collect, current-period notice
    waits, member who left -> SKIPPED, paused company builds nothing), schedule on / off + self-heal; S2
    `who_gets_which_mail` updated (DAILY member's approval now goes at once).
  - Libraries: none new; `jiff` 0.2.46 (workspace dependency already used by tasks / people / attendance) added to alerts.
  - Deviations: (1) the time zone is the company's `general.timezone` (orch brief), not a fixed +03:00; (2) the period
    of a digest row is not stored (no migration): delivery reads it from the member's mode at send time.
- S4 + S5 web (claude-web, 2026-12-26, PR #746, branch `task/T-0173-s4-s5-web` from main 3e56a07c):
  - Screens: `/admin/email` (`EmailSettingsPage`, `alerts.email.manage`; reached from the settings hub ALERTS section link
    «الإشعارات بالبريد الإلكتروني»), `/me/email` (`MyEmailPage`; «خدماتي» → «إشعارات البريد» and a link on `/notifications`).
  - Model `emailModel.ts`: `passwordState` (none / keep / again / dropped; `again` = host, port, security or user name changed
    while a password is saved → warning + required box before save, s727-1), `parseEmailDraft` (server checks, password
    absent when empty, transport always COMPANY), `emailServerErrors` (every S1 field code → its field), `toMyUpdate` (never a
    mandatory kind), `myEmailRefusal` (MANDATORY_KIND names the kind).
  - Mock `web/src/mocks/emailHandlers.ts`: the S1 rules (400 VALIDATION_FAILED field codes, E9 names, s727-1 password rule,
    UNTESTED reset only when the server changed, 409 NOT_CONFIGURED, 429 after 5, MANDATORY_KIND / UNKNOWN_KIND / DUPLICATE).
  - Tests: `web/src/modules/notifications/email.test.tsx` (model + both pages, ar and en). Run: CI only (no local npm).
    CI result: see the PR checks (filled at hand-off in the daily report).
  - Not done here: the log / resend / suppressions / summary (S2 not built); `/open/notifications/:id` (E6, needs S2 links);
    three facts the me page cannot say yet → issue `reports/issues/2026-12-26_T-0173-s5_my-email-preferences-gaps.md`.
  - Lock extensions (card S5 lists the router file and one menu link): `web/src/app/App.tsx` (two routes),
    `web/src/app/layout/NavLinks.tsx` (one item), `packages/i18n/locales/*/{admin,common}.json` (link + menu words).
- S4 web, the mail log (claude-web, 2026-12-26, branch `task/T-0173-s4-web` from main 09e54709, on the S2 contract of #752):
  - Screen: `/admin/email/log` (`EmailLogPage`, `alerts.email.manage`; without it the denied state and no request). Reached
    from the settings hub ALERTS link «سجل البريد والأشخاص الموقوف عنهم البريد» and the «سجل البريد» button on `/admin/email`.
  - Shows: company state (paused after AUTH_FAILED with the link to `/admin/email`; off; no server; unreachable), the summary
    (last 24 h sent / not sent / may have been sent, members, turned off, stopped: two separate facts, never summed), filters
    status / type / from / to (Saudi days, `from` after `to` refused before asking and 400 AFTER_TO mapped), every mail with
    its state in plain ar + en words (`emailLogModel.explainDelivery`: QUEUED + retry time, FAILED after the last temporary
    refusal, OUTCOME_UNKNOWN "may have arrived, never resent by itself", SKIPPED / SUPPRESSED reasons, every `last_result`
    code of the server + unknown), the SMTP reply CODE only (no reply text exists), attempts, "resend of an earlier message".
  - "Send again" only when `resendable` and FAILED / OUTCOME_UNKNOWN and not TEST; OUTCOME_UNKNOWN dialog warns it may arrive
    twice; 409 ALREADY_RESENT / NOT_RESENDABLE and 404 each say why and re-read the log on close.
  - People who get no e-mail: one row per member with every reason (HR_MARKED = no mail whatever the address;
    PERMANENT_REFUSAL = his current address only, a new login e-mail lifts it), "resume e-mail" (DELETE clears every
    reason; a warning when the address was refused), "stop e-mail to this person" from a log row (HR_MARKED, not offered
    when he is marked already). 404s said in words.
  - Mock `web/src/mocks/emailHandlers.ts`: log / resend / summary / suppressions with the S2 rules; demo `demoEmailLog()`.
  - Tests: `web/src/modules/notifications/emailLog.test.tsx` (model + page, ar and en). Run: CI only (no local npm).
  - Not done: member filter (contract has none) -> issue `reports/issues/2026-12-26_1620_T-0173-s4_mail-log-member-filter.md`;
    in-app `EMAIL_DELIVERY_FAILING` (needs a server notification kind; orch brief: out of scope) -> open question in the PR.
  - Lock extensions: `web/src/app/App.tsx` (one route), `packages/i18n/locales/*/admin.json` (hub link + search words),
    `packages/i18n/test/i18n.test.ts` (one allowed Latin template `notifications:email.log.content_item`).

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-21 claude-research: made build-ready (orch brief). Code read at origin/main 2bc6a78e (alerts, jobs, secrets,
  tenancy settings, migrations 0002 / 0012 / 0028, demo compose). Library versions and licenses read at crates.io and
  docs.rs on 2026-12-21. T-0151 dependency removed (login e-mail is enough). D1 conflict with ADR-0010 raised; Owner
  questions Q1, Q2. Nothing built or run.
- 2026-12-21 claude-ux: S0 done — mail texts ar/en as minijinja templates (`specs/ux/email-templates/`, copied unchanged
  by claude-backend into `alerts`), screen copy for S4/S5, `EMAIL_DELIVERY_FAILING`, every refusal incl. E9 (`specs/ux/17-email-notifications.md`).
  Proposed `last_result` codes (A1) and an `_AUTH` variant param (A2) for S2 to confirm. No Rust touched.
- 2026-12-26 claude-backend: claimed S1 (orch brief, migration 0092). Ported the unpushed 2026-12-21 WIP branch
  `task/T-0173-s1-email` (was 0077) onto main, fixed it against today's code, PR #727. D1 left open (not decided here).
- 2026-12-26 claude-backend: security s727-1 fixed — a stored SMTP password is kept only while host, port, security and
  username stay the same; any of them changed without a new password → 400 `smtp.password` REQUIRED, secret and server
  unchanged (DB test in `email_db.rs`). s727-9 (drop app_worker INSERT/UPDATE on `email_preferences`) NOT done: the db
  `TENANT_TABLES` fixtures and the isolation FK probe write that table as both runtime roles, so it is not a one-line
  grant change (needs role-specific fixtures) → stays on T-0116.
- 2026-12-26 claude-backend: S2 built (orch brief, migration 0095, D1 decided by orch and written into ADR-0010 as an
  amendment). PR #752. EMAIL_DELIVERY_FAILING left open for orch.
- 2026-12-26 claude-web: S4 (settings page without the log) + S5 (my e-mail choices) built against the S1 contract, PR #746.
  Copy from spec 17 §5; new lines written by claude-web (password again / dropped, UNRESOLVABLE, username / password codes,
  test refresh, DAILY / WEEKLY without the hour) wait for claude-ux.
- 2026-12-26 claude-backend: S2 migration renumbered 0096 -> 0095 (orch decision; stripped hash unchanged
  c64dda2e…); security s752-1 fixed (address suppressed only for a mailbox-level RCPT refusal, enhanced status 5.1.x /
  5.2.1; 5.7.x relaying denied or no enhanced status fails the mail without suppressing; tests), s752-2 comment fixed
  (hash = pseudonymous personal data; HMAC on T-0116). Orch decisions: EMAIL_DELIVERY_FAILING -> S4; HR_MARKED / hash
  split confirmed; digest rows as notices until S3; s727-2 open; dropping `alerts.email.test` OK.
- 2026-12-26 claude-web: S4 mail log built on the S2 contract (log, send again once, summary, stopped members, paused
  state). Member filter not in the contract (issue); EMAIL_DELIVERY_FAILING left open per orch brief.
- 2026-12-26 claude-backend: S3 built (orch brief: branch on S2, no migration). Digest per member and period in the
  company time zone, mandatory kinds instant for digest members, DIGEST rows rendered as digests. PR opened (see daily
  report); waits for #752.
- 2026-12-26 claude-backend: q752-1 (QA Major on #752) folded into S3 / PR #766 per orch, no migration: the collector
  selects only notices that go now (the `mailed_now` rule in SQL: mandatory kinds, or INSTANT and not muted), so the
  5 000 run limit counts mail-bound notices only and each is linked to its mail (read once); digest-waiting, OFF-optional
  and muted notices are never selected. Test `skipped_notices_never_block_a_new_instant_one` (> limit skipped, a new
  INSTANT notice still goes). Orch decided the four S3 questions: no `digest_period` column now (T-0116), company hour,
  contract wording later, older notices after a mode change accepted.
- 2026-12-27 claude-backend: E10 follow-up built (orch brief; branch `task/T-0173-e10-failing-notice` from main 634a53d9,
  **no migration**: kind / entity type columns are pattern-checked, params is jsonb). New kind `EMAIL_DELIVERY_FAILING`
  (entity type `EMAIL_SENDING`, `entity_id` = the company, param `state` = AUTH_FAILED / FAILING, nothing else) in
  `alerts::email::failing`. Asked by the delivery job after a non-TEST mail ended FAILED, in its own transaction after
  the result is committed (a notice error is logged, never undoes the result). AUTH_FAILED when the server is paused
  (`transport_state`), else FAILING when >= 5 non-TEST mails created in the last 24 h are FAILED (window on
  `created_at`: no "ended at" column; 24 h covers the ~8.6 h retry chain). Recipients: ACTIVE members holding
  `alerts.email.manage` company-wide (`Holders::company_wide`, the grant the settings / log pages require), any role.
  Once a Saudi day per company: dedupe key `EMAIL_DELIVERY_FAILING:<company>:<Asia/Riyadh date>` (first state of the
  day wins). Never mailed: not in `EMAIL_KINDS` (collector + digest select only those). OpenAPI (kind, entity type,
  `params.state`) + regenerated api-client. Web untouched (unknown kind -> generic sentence, no link) -> claude-web
  adds the §5.7 lines and the link to the mail log of #772. Tests: unit (Saudi day boundary, state order, never an
  e-mail kind, params closed) + DB `failing_mail_tells_the_managers_once_a_day_and_only_in_app`,
  `a_paused_company_tells_auth_failed_once_per_saudi_day`.
- 2026-12-27 claude-backend: #790 orch decisions applied (no migration): (1) one notice per state and Saudi day (dedupe
  `<date>.<state>`, at most 2 a day; FAILING in the morning + AUTH_FAILED later both told); (2) 5 failed in 24 h on
  `created_at` kept, the 24 h now an upper bound; q790-1: only failures created after the company's last SENT mail count
  (one sent mail clears); q790-3: FAILING also on ONE failure at the server (`last_result` CONNECT_FAILED, TLS_FAILED,
  PLAINTEXT_NOT_ALLOWED, UNRESOLVABLE, FORBIDDEN_ADDRESS, or a final TEMPORARY_REFUSAL = retries used up), recipient
  refusals still need 5. Tests: per-state case, q790-3/q790-1, 24 h window (q790-7), A-fails / B-checks isolation (q790-8).
  q790-5 / q790-6 stay on T-0116. Web lines + link: claude-web after #772.
- 2026-12-27 claude-web: E10 web built (orch brief; branch `task/T-0173-e10-web` from main 2bc100cd, no new dependency).
  `EMAIL_DELIVERY_FAILING` in KNOWN_KINDS; sentence = spec 17 §5.7 verbatim: `state` AUTH_FAILED → `kind.EMAIL_DELIVERY_FAILING_AUTH`
  (points to the e-mail settings), any other state → `kind.EMAIL_DELIVERY_FAILING`; neither says "now" (q790-4, pinned by a
  test). Entity `EMAIL_SENDING` links to `/admin/email/log?status=FAILED` only for who holds `alerts.email.manage`
  (`notificationHref` `managesEmail`; list + bell); others read the sentence without a link (the bell opens the list).
  The #772 log page did not read the URL: `paths.ts` `EMAIL_LOG_STATUS_PARAM` / `emailLogWithStatus` / `readEmailLogStatus`,
  `emailLogModel.logFiltersFromSearch` (only a contract status, else none); `EmailLogPage` opens on it (keyed, so a new
  link while the page is open starts again). Icon MailWarning. Mock `emailFailingNotifications()`. MSW tests in
  notifications.test (model, page ar/en with and without the right, bell) and emailLog.test (`?status=FAILED`).
  Not done: `settings.kinds.EMAIL_DELIVERY_FAILING` of §5.7 (the kind is never mailed, so no e-mail kinds list shows it).
- 2026-12-27 claude-web: #813 orch decision after claude-ux APPROVE (#815): AUTH_FAILED links to the e-mail settings
  `/admin/email` (the sentence says to fix the password there); FAILING and any unknown state keep
  `/admin/email/log?status=FAILED`. Still only with `alerts.email.manage`. Tests updated; checked in CI only.
