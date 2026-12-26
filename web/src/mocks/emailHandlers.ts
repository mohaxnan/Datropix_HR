import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  EmailLogEntry,
  EmailPurpose,
  EmailRecipientEmployee,
  EmailSettings,
  EmailSettingsUpdate,
  EmailStatus,
  EmailSuppression,
  MyEmailPreferences,
  MyEmailPreferencesUpdate,
  SmtpServer,
  SuppressionReason,
  TransportState,
} from '@/modules/notifications/emailApi';

/**
 * MSW handlers for the notice e-mail settings, the test mail and the person's own choices (T-0173 S1 contract,
 * rules of backend `alerts::email`): 400 VALIDATION_FAILED with the same field codes, the password write-only and
 * kept only while host, port, security and user name stay the same (s727-1), 409 `smtp` NOT_CONFIGURED and 429
 * after 5 tests an hour, MANDATORY_KIND for the approval kinds. The "worker" answers a test at once with
 * `testResult`. The mail log of S2 (`alerts::email::log`): filters by Saudi day, 400 `from` AFTER_TO, "send again"
 * once (409 `status` NOT_RESENDABLE / ALREADY_RESENT, 404), the summary, mark (HR_MARKED, idempotent, 404 for a
 * non-member) and clear (every open reason, 404 when none). Synthetic data only.
 */

/** `alerts::email::EMAIL_KINDS`: the kinds that can go by e-mail, approvals first, mandatory flag. */
export const MOCK_EMAIL_KINDS: ReadonlyArray<readonly [EmailSettings['kinds'][number]['kind'], boolean]> = [
  ['APPROVAL_WAITING', true],
  ['APPROVAL_REMINDER', true],
  ['REQUEST_APPROVED', false],
  ['REQUEST_REJECTED', false],
  ['LETTER_READY', false],
  ['PAYSLIP_AVAILABLE', false],
  ['TASK_DUE_TODAY', false],
  ['TASK_OVERDUE', false],
  ['DOCUMENT_EXPIRING', false],
];

const TESTS_PER_HOUR = 5;

export interface EmailDb {
  enabled: boolean;
  smtp: SmtpServer | null;
  /** The stored secret. Never part of any answer. */
  password: string | null;
  kinds: string[];
  digestHour: number;
  weeklyDay: number;
  /** Test mails requested in the current hour. */
  tests: number;
  /** What the worker finds when it sends the next test. */
  testResult: TransportState;
  mine: { language: MyEmailPreferences['language']; mode: MyEmailPreferences['mode']; muted: string[] };
  /** Every body the server received (tests read that no password goes back). */
  received: unknown[];
  /** The outbox, newest first (`resendable` is worked out on every read, like the server). */
  log: MockMailRow[];
  /** Open suppressions, newest first. */
  suppressions: Array<{ membership_id: string; reason: SuppressionReason; created_at: string }>;
  /** The company's active members and their employee (null = none). */
  members: Record<string, EmailRecipientEmployee | null>;
  /** Of them, who chose OFF. */
  membersOff: number;
}

export type MockMailRow = Omit<EmailLogEntry, 'resendable'>;

export const MOCK_SMTP: SmtpServer = {
  host: 'smtp.example.com',
  port: 587,
  security: 'STARTTLS',
  username: 'hr-notices@example.com',
  from_address: 'hr-notices@example.com',
  from_name_ar: 'الموارد البشرية',
  from_name_en: 'Human Resources',
  reply_to: null,
  password_set: true,
  transport_state: 'OK',
  verified_at: '2026-12-20T07:00:00.000Z',
};

export function createEmailDb(over: Partial<EmailDb> = {}): EmailDb {
  return {
    enabled: false,
    smtp: null,
    password: null,
    kinds: MOCK_EMAIL_KINDS.map(([kind]) => kind),
    digestHour: 7,
    weeklyDay: 0,
    tests: 0,
    testResult: 'OK',
    mine: { language: null, mode: 'INSTANT', muted: [] },
    received: [],
    log: [],
    suppressions: [],
    members: { ...MOCK_MEMBERS },
    membersOff: 0,
    ...over,
  };
}

const employee = (n: number, ar: string, en: string): EmailRecipientEmployee => ({
  id: `e0000000-0000-4000-8000-${n.toString().padStart(12, '0')}`,
  employee_code: `EMP-${n.toString().padStart(4, '0')}`,
  full_name_ar: ar,
  full_name_en: en,
});

/** Synthetic members (membership id → employee). The last one has no employee record. */
export const MOCK_MEMBER_IDS = {
  sara: 'a0000000-0000-4000-8000-000000000001',
  khalid: 'a0000000-0000-4000-8000-000000000002',
  mona: 'a0000000-0000-4000-8000-000000000003',
  noEmployee: 'a0000000-0000-4000-8000-000000000004',
} as const;

export const MOCK_MEMBERS: Record<string, EmailRecipientEmployee | null> = {
  [MOCK_MEMBER_IDS.sara]: employee(1, 'سارة أحمد', 'Sara Ahmed'),
  [MOCK_MEMBER_IDS.khalid]: employee(2, 'خالد علي', 'Khalid Ali'),
  [MOCK_MEMBER_IDS.mona]: employee(3, 'منى سالم', 'Mona Salem'),
  [MOCK_MEMBER_IDS.noEmployee]: null,
};

let mailCounter = 0;

/** One outbox row; defaults = a notice sent a minute ago. */
export function mockMail(over: Partial<MockMailRow> & { status: EmailStatus }): MockMailRow {
  mailCounter += 1;
  const created = over.created_at ?? new Date(Date.now() - 60_000).toISOString();
  return {
    id: `0b000000-0000-4000-8000-${mailCounter.toString(16).padStart(12, '0')}`,
    recipient: { membership_id: MOCK_MEMBER_IDS.sara, employee: null },
    purpose: 'NOTICE',
    kind_counts: [{ kind: 'APPROVAL_WAITING', count: 1 }],
    attempts: over.status === 'QUEUED' || over.status === 'SKIPPED' || over.status === 'SUPPRESSED' ? 0 : 1,
    last_result: null,
    smtp_code: null,
    next_attempt_at: null,
    sent_at: over.status === 'SENT' ? created : null,
    resent_from: null,
    ...over,
    created_at: created,
  };
}

/** The demo: one mail of each kind of outcome, and one member stopped by a permanent refusal. */
export function demoEmailLog(): Partial<EmailDb> {
  const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  const { sara, khalid, mona, noEmployee } = MOCK_MEMBER_IDS;
  return {
    membersOff: 1,
    suppressions: [{ membership_id: mona, reason: 'PERMANENT_REFUSAL', created_at: ago(300) }],
    log: [
      mockMail({ status: 'QUEUED', recipient: { membership_id: khalid, employee: null }, attempts: 1, last_result: 'TEMPORARY_REFUSAL', smtp_code: 451, next_attempt_at: ago(-4), created_at: ago(2) }),
      mockMail({ status: 'SENT', recipient: { membership_id: sara, employee: null }, kind_counts: [{ kind: 'APPROVAL_WAITING', count: 3 }, { kind: 'LETTER_READY', count: 1 }], created_at: ago(20) }),
      mockMail({ status: 'OUTCOME_UNKNOWN', recipient: { membership_id: khalid, employee: null }, last_result: 'CONNECTION_LOST', created_at: ago(60) }),
      mockMail({ status: 'FAILED', recipient: { membership_id: mona, employee: null }, last_result: 'RECIPIENT_REFUSED', smtp_code: 550, created_at: ago(300) }),
      mockMail({ status: 'SUPPRESSED', recipient: { membership_id: mona, employee: null }, last_result: 'ADDRESS_SUPPRESSED', kind_counts: [{ kind: 'TASK_OVERDUE', count: 1 }], created_at: ago(200) }),
      mockMail({ status: 'SKIPPED', recipient: { membership_id: noEmployee, employee: null }, last_result: 'NOT_ACTIVE', created_at: ago(400) }),
      mockMail({ status: 'SENT', recipient: { membership_id: sara, employee: null }, purpose: 'TEST', kind_counts: [], created_at: ago(600) }),
    ].sort((a, b) => b.created_at.localeCompare(a.created_at)),
  };
}

/** A company that saved its server and has e-mail on (the demo). */
export function configuredEmailDb(over: Partial<EmailDb> = {}): EmailDb {
  return createEmailDb({ enabled: true, smtp: { ...MOCK_SMTP }, password: 'mock-secret', ...over });
}

type Problem = { field: string; code: string };

function invalid(details: Problem[]) {
  return HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'invalid', request_id: null, details } }, { status: 400 });
}

function view(db: EmailDb): EmailSettings {
  return {
    enabled: db.enabled,
    transport: 'COMPANY',
    smtp: db.smtp ? { ...db.smtp } : null,
    kinds: MOCK_EMAIL_KINDS.map(([kind, mandatory]) => ({ kind, enabled: db.kinds.includes(kind), mandatory })),
    digest_hour: db.digestHour,
    weekly_day: db.weeklyDay,
    platform_sender_available: false,
  };
}

function myView(db: EmailDb): MyEmailPreferences {
  return {
    language: db.mine.language,
    mode: db.mine.mode,
    muted_kinds: db.mine.muted as MyEmailPreferences['muted_kinds'],
    kinds: MOCK_EMAIL_KINDS.map(([kind, mandatory]) => ({ kind, mandatory, company_enabled: db.kinds.includes(kind) })),
  };
}

const ADDRESS = /^[^\s@]+@[^\s@]+$/;
const optional = (text: string | null | undefined) => (text && text.trim() !== '' ? text.trim() : null);

/** E9 in miniature: the names a test uses for "internal" and "does not resolve". */
function hostRefusal(host: string): string | null {
  if (host === 'localhost' || /^(127\.|10\.|192\.168\.|169\.254\.)/.test(host) || host === '::1') return 'FORBIDDEN_ADDRESS';
  if (host.endsWith('.invalid')) return 'UNRESOLVABLE';
  return null;
}

function checkSettings(body: EmailSettingsUpdate): Problem[] {
  const problems: Problem[] = [];
  if (body.transport === 'PLATFORM') problems.push({ field: 'transport', code: 'NOT_AVAILABLE' });
  if (!(body.digest_hour >= 0 && body.digest_hour <= 23)) problems.push({ field: 'digest_hour', code: 'OUT_OF_RANGE' });
  if (!(body.weekly_day >= 0 && body.weekly_day <= 6)) problems.push({ field: 'weekly_day', code: 'OUT_OF_RANGE' });
  const seen: string[] = [];
  body.kinds.forEach(({ kind }, index) => {
    if (!MOCK_EMAIL_KINDS.some(([one]) => one === kind)) problems.push({ field: `kinds[${index}].kind`, code: 'UNKNOWN_KIND' });
    else if (seen.includes(kind)) problems.push({ field: `kinds[${index}].kind`, code: 'DUPLICATE' });
    seen.push(kind);
  });
  const smtp = body.smtp;
  if (smtp) {
    const host = smtp.host.trim().toLowerCase();
    if (!host) problems.push({ field: 'smtp.host', code: 'REQUIRED' });
    else if (/\s/.test(host)) problems.push({ field: 'smtp.host', code: 'INVALID' });
    else {
      const refusal = hostRefusal(host);
      if (refusal) problems.push({ field: 'smtp.host', code: refusal });
    }
    if (![25, 465, 587, 2525].includes(smtp.port)) problems.push({ field: 'smtp.port', code: 'NOT_ALLOWED' });
    const username = optional(smtp.username);
    if (username && username.length > 254) problems.push({ field: 'smtp.username', code: 'INVALID' });
    if (smtp.password !== undefined && smtp.password !== null) {
      if (smtp.password.length === 0 || smtp.password.length > 512) problems.push({ field: 'smtp.password', code: 'INVALID' });
      if (!username) problems.push({ field: 'smtp.username', code: 'REQUIRED' });
    }
    if (!ADDRESS.test(smtp.from_address.trim())) problems.push({ field: 'smtp.from_address', code: 'INVALID' });
    const replyTo = optional(smtp.reply_to);
    if (replyTo && !ADDRESS.test(replyTo)) problems.push({ field: 'smtp.reply_to', code: 'INVALID' });
    for (const name of ['from_name_ar', 'from_name_en'] as const) {
      if ((optional(smtp[name])?.length ?? 0) > 100) problems.push({ field: `smtp.${name}`, code: 'INVALID' });
    }
  } else if (body.enabled) {
    problems.push({ field: 'smtp', code: 'REQUIRED' });
  }
  return problems;
}

/** Saves the server the way `alerts::email::settings::update` does. Returns the refusal, if any. */
function saveServer(db: EmailDb, input: NonNullable<EmailSettingsUpdate['smtp']>): Problem | null {
  const saved = db.smtp;
  const next = {
    host: input.host.trim().toLowerCase(),
    port: input.port,
    security: input.security,
    username: optional(input.username),
    from_address: input.from_address.trim(),
    from_name_ar: optional(input.from_name_ar),
    from_name_en: optional(input.from_name_en),
    reply_to: optional(input.reply_to),
  };
  const sameEndpoint =
    !!saved && saved.host === next.host && saved.port === next.port && saved.security === next.security && saved.username === next.username;
  const hadPassword = !!saved?.password_set;
  let password = db.password;
  let passwordChanged = false;
  if (next.username === null) {
    passwordChanged = hadPassword;
    password = null;
  } else if (input.password) {
    password = input.password;
    passwordChanged = true;
  } else if (hadPassword && !sameEndpoint) {
    // s727-1: a stored password goes only to the server it was given for.
    return { field: 'smtp.password', code: 'REQUIRED' };
  }
  const sameServer =
    sameEndpoint &&
    saved!.from_address === next.from_address &&
    saved!.from_name_ar === next.from_name_ar &&
    saved!.from_name_en === next.from_name_en &&
    saved!.reply_to === next.reply_to;
  if (sameServer && !passwordChanged) return null;
  db.password = password;
  db.smtp = { ...next, password_set: password !== null, transport_state: 'UNTESTED', verified_at: null };
  return null;
}

function refused(status: number, code: string, details: Problem[], message = 'refused') {
  return HttpResponse.json({ error: { code, message, request_id: null, details } }, { status });
}

const notFound = () => refused(404, 'NOT_FOUND', [], 'Not found.');

/** The employee is read live, like the server's `MemberNames` port. */
function logView(db: EmailDb, row: MockMailRow): EmailLogEntry {
  const resent = db.log.some((other) => other.resent_from === row.id);
  return {
    ...row,
    recipient: { membership_id: row.recipient.membership_id, employee: db.members[row.recipient.membership_id] ?? null },
    resendable: (row.status === 'FAILED' || row.status === 'OUTCOME_UNKNOWN') && row.purpose !== 'TEST' && !resent,
  };
}

function suppressionView(db: EmailDb, membershipId?: string): EmailSuppression[] {
  return db.suppressions
    .filter((one) => !membershipId || one.membership_id === membershipId)
    .map((one) => ({ ...one, employee: db.members[one.membership_id] ?? null }));
}

/** The Saudi day (UTC+03:00) of an instant. */
const saudiDay = (instant: string) => new Date(Date.parse(instant) + 3 * 3_600_000).toISOString().slice(0, 10);

function logHandlers(db: EmailDb): RequestHandler[] {
  return [
    http.get('*/v1/alerts/email/log', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const status = query.get('status') as EmailStatus | null;
      const purpose = query.get('purpose') as EmailPurpose | null;
      const from = query.get('from');
      const to = query.get('to');
      if (from && to && from > to) return invalid([{ field: 'from', code: 'AFTER_TO' }]);
      const limit = Math.min(200, Math.max(1, Number(query.get('limit') ?? 50)));
      const offset = Number(query.get('cursor') ?? 0);
      const rows = db.log.filter(
        (row) =>
          (!status || row.status === status) &&
          (!purpose || row.purpose === purpose) &&
          (!from || saudiDay(row.created_at) >= from) &&
          (!to || saudiDay(row.created_at) <= to),
      );
      const page = rows.slice(offset, offset + limit);
      const more = offset + limit < rows.length;
      return HttpResponse.json({
        items: page.map((row) => logView(db, row)),
        page: { has_more: more, next_cursor: more ? String(offset + limit) : null },
      });
    }),
    http.post('*/v1/alerts/email/log/:id/resend', ({ params }) => {
      const row = db.log.find((one) => one.id === params.id);
      if (!row) return notFound();
      if (!(row.status === 'FAILED' || row.status === 'OUTCOME_UNKNOWN') || row.purpose === 'TEST') {
        return refused(409, 'CONFLICT', [{ field: 'status', code: 'NOT_RESENDABLE' }]);
      }
      if (db.log.some((one) => one.resent_from === row.id)) return refused(409, 'CONFLICT', [{ field: 'status', code: 'ALREADY_RESENT' }]);
      const copy = mockMail({
        status: 'QUEUED',
        recipient: row.recipient,
        purpose: row.purpose,
        kind_counts: row.kind_counts,
        attempts: 0,
        resent_from: row.id,
        next_attempt_at: new Date().toISOString(),
        created_at: new Date().toISOString(),
      });
      db.log.unshift(copy);
      return HttpResponse.json({ outbox_id: copy.id }, { status: 202 });
    }),
    http.get('*/v1/alerts/email/summary', () => {
      const since = Date.now() - 24 * 3_600_000;
      const recent = db.log.filter((row) => Date.parse(row.created_at) > since);
      const count = (status: EmailStatus) => recent.filter((row) => row.status === status).length;
      return HttpResponse.json({
        members: Object.keys(db.members).length,
        members_off: db.membersOff,
        suppressed: new Set(db.suppressions.map((one) => one.membership_id)).size,
        last_24h: { sent: count('SENT'), failed: count('FAILED'), unknown: count('OUTCOME_UNKNOWN') },
      });
    }),
    http.get('*/v1/alerts/email/suppressions', () => HttpResponse.json({ items: suppressionView(db) })),
    http.post('*/v1/alerts/email/suppressions', async ({ request }) => {
      const body = (await request.json()) as { membership_id: string };
      db.received.push(body);
      if (!(body.membership_id in db.members)) return notFound();
      if (!db.suppressions.some((one) => one.membership_id === body.membership_id && one.reason === 'HR_MARKED')) {
        db.suppressions.unshift({ membership_id: body.membership_id, reason: 'HR_MARKED', created_at: new Date().toISOString() });
      }
      return HttpResponse.json({ items: suppressionView(db, body.membership_id) });
    }),
    http.delete('*/v1/alerts/email/suppressions/:membershipId', ({ params }) => {
      const open = db.suppressions.filter((one) => one.membership_id === params.membershipId);
      if (open.length === 0) return notFound();
      db.suppressions = db.suppressions.filter((one) => one.membership_id !== params.membershipId);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}

export function createEmailHandlers(db: EmailDb): RequestHandler[] {
  return [
    ...logHandlers(db),
    http.get('*/v1/alerts/email/settings', () => HttpResponse.json(view(db))),
    http.put('*/v1/alerts/email/settings', async ({ request }) => {
      const body = (await request.json()) as EmailSettingsUpdate;
      db.received.push(body);
      const problems = checkSettings(body);
      if (problems.length) return invalid(problems);
      if (body.smtp) {
        const refusal = saveServer(db, body.smtp);
        if (refusal) return invalid([refusal]);
      } else {
        db.smtp = null;
        db.password = null;
      }
      db.enabled = body.enabled;
      db.kinds = MOCK_EMAIL_KINDS.map(([kind]) => kind).filter((kind) => body.kinds.some((one) => one.kind === kind && one.enabled));
      db.digestHour = body.digest_hour;
      db.weeklyDay = body.weekly_day;
      return HttpResponse.json(view(db));
    }),
    http.post('*/v1/alerts/email/test', () => {
      if (!db.smtp) {
        return HttpResponse.json(
          { error: { code: 'CONFLICT', message: 'No mail server is saved.', request_id: null, details: [{ field: 'smtp', code: 'NOT_CONFIGURED' }] } },
          { status: 409 },
        );
      }
      db.tests += 1;
      if (db.tests > TESTS_PER_HOUR) {
        return HttpResponse.json(
          { error: { code: 'RATE_LIMITED', message: 'Too many test mails in the last hour.', request_id: null, details: [] } },
          { status: 429 },
        );
      }
      // The worker sends it with the saved server and writes the result.
      db.smtp = {
        ...db.smtp,
        transport_state: db.testResult,
        verified_at: db.testResult === 'OK' ? new Date().toISOString() : db.smtp.verified_at,
      };
      return HttpResponse.json({ outbox_id: `e7e57000-0000-4000-8000-${db.tests.toString(16).padStart(12, '0')}` }, { status: 202 });
    }),
    http.get('*/v1/me/email-preferences', () => HttpResponse.json(myView(db))),
    http.put('*/v1/me/email-preferences', async ({ request }) => {
      const body = (await request.json()) as MyEmailPreferencesUpdate;
      db.received.push(body);
      const problems: Problem[] = [];
      const muted: string[] = [];
      body.muted_kinds.forEach((code, index) => {
        const known = MOCK_EMAIL_KINDS.find(([kind]) => kind === code);
        if (!known) problems.push({ field: `muted_kinds[${index}]`, code: 'UNKNOWN_KIND' });
        else if (known[1]) problems.push({ field: `muted_kinds[${index}]`, code: 'MANDATORY_KIND' });
        else if (muted.includes(code)) problems.push({ field: `muted_kinds[${index}]`, code: 'DUPLICATE' });
        else muted.push(code);
      });
      if (problems.length) return invalid(problems);
      // Stored in the catalog order.
      const order: string[] = MOCK_EMAIL_KINDS.map(([kind]) => kind);
      muted.sort((a, b) => order.indexOf(a) - order.indexOf(b));
      db.mine ={ language: body.language ?? null, mode: body.mode, muted };
      return HttpResponse.json(myView(db));
    }),
  ];
}
