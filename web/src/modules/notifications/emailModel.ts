import type {
  EmailMode,
  EmailSettings,
  EmailSettingsUpdate,
  MailLanguage,
  MyEmailPreferences,
  MyEmailPreferencesUpdate,
  SmtpSecurity,
  SmtpServer,
  SmtpServerInput,
} from './emailApi';

/** Ports the server allows (E9); 587 first, it is the usual submission port. */
export const EMAIL_PORTS = [587, 465, 25, 2525] as const;
export const SMTP_SECURITIES: readonly SmtpSecurity[] = ['STARTTLS', 'TLS'];
export const EMAIL_MODES: readonly EmailMode[] = ['INSTANT', 'DAILY', 'WEEKLY', 'OFF'];
export const MAIL_LANGUAGES: readonly MailLanguage[] = ['AR', 'EN'];
export const DIGEST_HOURS = Array.from({ length: 24 }, (_, hour) => hour);
export const WEEK_DAYS = Array.from({ length: 7 }, (_, day) => day);

/** Server limits (backend `alerts::email::settings`). */
const NAME_MAX = 100;
const ADDRESS_MAX = 254;
const PASSWORD_MAX = 512;

/** The text fields of the company's server, as typed. */
export interface ServerDraft {
  host: string;
  port: string;
  security: SmtpSecurity;
  username: string;
  password: string;
  from_address: string;
  from_name_ar: string;
  from_name_en: string;
  reply_to: string;
}

export interface EmailDraft {
  enabled: boolean;
  server: ServerDraft;
  /** The password box is open (a saved password is replaced only when this is true and a value is typed). */
  replacePassword: boolean;
  /** Kind code → sent by e-mail. */
  kinds: Record<string, boolean>;
  digestHour: string;
  weeklyDay: string;
}

export function draftFromSettings(settings: EmailSettings): EmailDraft {
  const smtp = settings.smtp;
  return {
    enabled: settings.enabled,
    server: {
      host: smtp?.host ?? '',
      port: String(smtp?.port ?? EMAIL_PORTS[0]),
      security: smtp?.security ?? 'STARTTLS',
      username: smtp?.username ?? '',
      password: '',
      from_address: smtp?.from_address ?? '',
      from_name_ar: smtp?.from_name_ar ?? '',
      from_name_en: smtp?.from_name_en ?? '',
      reply_to: smtp?.reply_to ?? '',
    },
    replacePassword: !smtp?.password_set,
    kinds: Object.fromEntries(settings.kinds.map(({ kind, enabled }) => [kind, enabled])),
    digestHour: String(settings.digest_hour),
    weeklyDay: String(settings.weekly_day),
  };
}

const optional = (text: string): string | null => (text.trim() === '' ? null : text.trim());

/** Every server box is empty: the company has (or keeps) no server. The port and security are choices, not text. */
export function serverIsBlank(server: ServerDraft): boolean {
  return [server.host, server.username, server.password, server.from_address, server.from_name_ar, server.from_name_en, server.reply_to].every(
    (text) => text.trim() === '',
  );
}

/**
 * Host, port, security or user name differ from the saved server: the server then refuses to keep the stored
 * password (400 `smtp.password` REQUIRED, s727-1). Compared the way the server stores them (host trimmed, lower case).
 */
export function endpointChanged(server: ServerDraft, saved: SmtpServer | null): boolean {
  if (!saved) return false;
  return (
    server.host.trim().toLowerCase() !== saved.host.toLowerCase() ||
    Number(server.port) !== saved.port ||
    server.security !== saved.security ||
    optional(server.username) !== (saved.username ?? null)
  );
}

/**
 * What happens to the saved password on save:
 * - `none`: nothing is saved (a typed one is stored);
 * - `keep`: an empty box keeps it;
 * - `again`: the endpoint changed, a new one must be typed (said before the user saves);
 * - `dropped`: no user name any more, the server removes it.
 */
export type PasswordState = 'none' | 'keep' | 'again' | 'dropped';

export function passwordState(server: ServerDraft, saved: SmtpServer | null): PasswordState {
  if (!saved?.password_set) return 'none';
  if (optional(server.username) === null) return 'dropped';
  return endpointChanged(server, saved) ? 'again' : 'keep';
}

/** The draft differs from what is saved (the test mail uses the saved server only, spec 17 D4). */
export function emailDraftDirty(draft: EmailDraft, settings: EmailSettings): boolean {
  const base = draftFromSettings(settings);
  return (
    JSON.stringify({ ...draft, replacePassword: false }) !== JSON.stringify({ ...base, replacePassword: false }) ||
    draft.server.password !== ''
  );
}

/** A field of the settings form that can carry an error (i18n `email.error.<code>`). */
export type EmailField =
  | 'host'
  | 'port'
  | 'security'
  | 'username'
  | 'password'
  | 'from_address'
  | 'from_name_ar'
  | 'from_name_en'
  | 'reply_to'
  | 'server'
  | 'kinds'
  | 'digest_hour'
  | 'weekly_day'
  | 'transport';
export type EmailErrors = Partial<Record<EmailField, string>>;

/** Loose address check (the server parses it exactly): one `@`, text on both sides, no spaces, printable ASCII. */
const ADDRESS = /^[^\s@]+@[^\s@]+$/;
const PRINTABLE_ASCII = /^[ -~]+$/;
const isAddress = (text: string) => text.length <= ADDRESS_MAX && ADDRESS.test(text) && PRINTABLE_ASCII.test(text);
/** A control character (the server refuses them in names and passwords). */
const hasControl = (text: string) => [...text].some((char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127);

function checkServer(server: ServerDraft, saved: SmtpServer | null, errors: EmailErrors): SmtpServerInput {
  const host = server.host.trim();
  if (host === '') errors.host = 'host_required';
  else if (host.length > 253 || /\s/.test(host)) errors.host = 'host_invalid';
  const port = Number(server.port);
  if (!EMAIL_PORTS.includes(port as (typeof EMAIL_PORTS)[number])) errors.port = 'port';
  if (!SMTP_SECURITIES.includes(server.security)) errors.security = 'security';
  const username = optional(server.username);
  if (username && (username.length > ADDRESS_MAX || hasControl(username))) errors.username = 'username_invalid';
  const password = server.password;
  if (password !== '') {
    if (password.length > PASSWORD_MAX || hasControl(password)) errors.password = 'password_invalid';
    if (!username) errors.username = 'username_required';
  } else if (passwordState(server, saved) === 'again') {
    errors.password = 'password_required';
  }
  const from = server.from_address.trim();
  if (!isAddress(from)) errors.from_address = 'from_address';
  const replyTo = optional(server.reply_to);
  if (replyTo && !isAddress(replyTo)) errors.reply_to = 'reply_to';
  for (const name of ['from_name_ar', 'from_name_en'] as const) {
    const value = optional(server[name]);
    if (value && (value.length > NAME_MAX || hasControl(value))) errors[name] = 'from_name';
  }
  return {
    host,
    port,
    security: server.security,
    username,
    // Absent = keep the stored password (contract); a value replaces it.
    ...(password !== '' ? { password } : {}),
    from_address: from,
    from_name_ar: optional(server.from_name_ar),
    from_name_en: optional(server.from_name_en),
    reply_to: replyTo,
  };
}

/** Checks the draft the way the server does, and builds the `PUT` body. */
export function parseEmailDraft(
  draft: EmailDraft,
  settings: EmailSettings,
): { ok: true; body: EmailSettingsUpdate } | { ok: false; errors: EmailErrors } {
  const errors: EmailErrors = {};
  const smtp = serverIsBlank(draft.server) ? null : checkServer(draft.server, settings.smtp, errors);
  if (!smtp && draft.enabled) errors.server = 'no_server';
  if (Object.keys(errors).length > 0) return { ok: false, errors };
  return {
    ok: true,
    body: {
      enabled: draft.enabled,
      // The platform sender does not exist (`platform_sender_available` is always false, NOT_AVAILABLE).
      transport: 'COMPANY',
      smtp,
      kinds: settings.kinds.map(({ kind }) => ({ kind, enabled: draft.kinds[kind] ?? false })),
      digest_hour: Number(draft.digestHour),
      weekly_day: Number(draft.weeklyDay),
    },
  };
}

const SMTP_FIELDS: Readonly<Record<string, EmailField>> = {
  'smtp.host': 'host',
  'smtp.port': 'port',
  'smtp.security': 'security',
  'smtp.username': 'username',
  'smtp.password': 'password',
  'smtp.from_address': 'from_address',
  'smtp.reply_to': 'reply_to',
  'smtp.from_name_ar': 'from_name_ar',
  'smtp.from_name_en': 'from_name_en',
};

function messageOf(field: EmailField, code: string): string {
  switch (field) {
    case 'host':
      return code === 'FORBIDDEN_ADDRESS'
        ? 'host_forbidden'
        : code === 'UNRESOLVABLE'
          ? 'host_unresolvable'
          : code === 'REQUIRED'
            ? 'host_required'
            : 'host_invalid';
    case 'username':
      return code === 'REQUIRED' ? 'username_required' : 'username_invalid';
    case 'password':
      return code === 'REQUIRED' ? 'password_required' : 'password_invalid';
    case 'from_name_ar':
    case 'from_name_en':
      return 'from_name';
    case 'kinds':
      return 'unknown_kind';
    case 'transport':
      return 'platform_unavailable';
    case 'server':
      return 'no_server';
    default:
      return field;
  }
}

/** The `400` field codes of `PUT /v1/alerts/email/settings`, each under its field. Null when none is known. */
export function emailServerErrors(details: ReadonlyArray<{ field: string; code: string }>): EmailErrors | null {
  const errors: EmailErrors = {};
  for (const { field, code } of details) {
    const known: EmailField | undefined =
      SMTP_FIELDS[field] ??
      (field === 'smtp' ? 'server' : undefined) ??
      (/^kinds\[\d+\]/.test(field) ? 'kinds' : undefined) ??
      (field === 'digest_hour' || field === 'weekly_day' || field === 'transport' ? field : undefined);
    if (known && !errors[known]) errors[known] = messageOf(known, code);
  }
  return Object.keys(errors).length > 0 ? errors : null;
}

/** "7:00 AM" in the reader's locale (a wall-clock hour of Saudi time: shown as is, no conversion). */
export function hourLabel(hour: number, localeTag: string): string {
  return new Intl.DateTimeFormat(localeTag, { hour: 'numeric', minute: '2-digit', timeZone: 'UTC' }).format(
    new Date(Date.UTC(2026, 0, 4, hour)),
  );
}

/** 0 = Sunday … 6 = Saturday (4 January 2026 is a Sunday). */
export function weekDayLabel(day: number, localeTag: string): string {
  return new Intl.DateTimeFormat(localeTag, { weekday: 'long', timeZone: 'UTC' }).format(new Date(Date.UTC(2026, 0, 4 + day)));
}

// ── The person's own choices (S5) ──────────────────────────────────────────────────────────────────────

export interface MyEmailDraft {
  language: MailLanguage | null;
  mode: EmailMode;
  /** Optional kinds the person turned off. */
  muted: string[];
}

export function myDraftFrom(prefs: MyEmailPreferences): MyEmailDraft {
  return { language: prefs.language ?? null, mode: prefs.mode, muted: [...prefs.muted_kinds] };
}

/** The kinds the page lists (the company sends them), split into locked (mandatory) and optional ones. */
export function myKinds(prefs: MyEmailPreferences) {
  const sent = prefs.kinds.filter(({ company_enabled }) => company_enabled);
  return {
    locked: sent.filter(({ mandatory }) => mandatory).map(({ kind }) => kind),
    optional: sent.filter(({ mandatory }) => !mandatory).map(({ kind }) => kind),
    inAppOnly: prefs.kinds.length - sent.length,
  };
}

/** The company sends no kind by e-mail: nothing to choose. */
export function companySendsNothing(prefs: MyEmailPreferences): boolean {
  return !prefs.kinds.some(({ company_enabled }) => company_enabled);
}

/**
 * The `PUT` body. A mandatory kind is never sent as muted (the server refuses it, MANDATORY_KIND); an optional
 * kind the company does not send now keeps the person's earlier choice.
 */
export function toMyUpdate(draft: MyEmailDraft, prefs: MyEmailPreferences): MyEmailPreferencesUpdate {
  const mandatory = new Set<string>(prefs.kinds.filter(({ mandatory }) => mandatory).map(({ kind }) => kind));
  const order: string[] = prefs.kinds.map(({ kind }) => kind);
  const muted = [...new Set(draft.muted)].filter((kind) => !mandatory.has(kind));
  muted.sort((a, b) => order.indexOf(a) - order.indexOf(b));
  return { language: draft.language, mode: draft.mode, muted_kinds: muted };
}

/** A refusal of `PUT /v1/me/email-preferences`: the first one, with the kind it names. */
export function myEmailRefusal(
  details: ReadonlyArray<{ field: string; code: string }>,
  sent: readonly string[],
): { key: 'mandatory_kind' | 'muted_unknown'; kind: string | null } | null {
  for (const { field, code } of details) {
    const match = /^muted_kinds\[(\d+)\]$/.exec(field);
    if (!match) continue;
    const kind = sent[Number(match[1])] ?? null;
    return { key: code === 'MANDATORY_KIND' ? 'mandatory_kind' : 'muted_unknown', kind };
  }
  return null;
}
