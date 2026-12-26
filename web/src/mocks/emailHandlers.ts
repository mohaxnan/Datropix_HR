import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  EmailSettings,
  EmailSettingsUpdate,
  MyEmailPreferences,
  MyEmailPreferencesUpdate,
  SmtpServer,
  TransportState,
} from '@/modules/notifications/emailApi';

/**
 * MSW handlers for the notice e-mail settings, the test mail and the person's own choices (T-0173 S1 contract,
 * rules of backend `alerts::email`): 400 VALIDATION_FAILED with the same field codes, the password write-only and
 * kept only while host, port, security and user name stay the same (s727-1), 409 `smtp` NOT_CONFIGURED and 429
 * after 5 tests an hour, MANDATORY_KIND for the approval kinds. The "worker" answers a test at once with
 * `testResult`. Synthetic data only.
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
}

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
    ...over,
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

export function createEmailHandlers(db: EmailDb): RequestHandler[] {
  return [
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
