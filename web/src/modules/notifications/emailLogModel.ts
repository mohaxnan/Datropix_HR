import type { ApiFailure } from '@/lib/apiResult';
import type { EmailLogEntry, EmailLogQuery, EmailPurpose, EmailSettings, EmailStatus, EmailSuppression, SuppressionReason } from './emailApi';
import { readEmailLogStatus } from './paths';

/** Every delivery state of the contract, in the order of the filter list. */
export const EMAIL_STATUSES: readonly EmailStatus[] = ['QUEUED', 'SENDING', 'SENT', 'FAILED', 'OUTCOME_UNKNOWN', 'SKIPPED', 'SUPPRESSED'];
export const EMAIL_PURPOSES: readonly EmailPurpose[] = ['NOTICE', 'DIGEST', 'TEST'];

/**
 * The `last_result` codes the server writes (backend `alerts::email` deliver / smtp / address / collect). Each has a
 * sentence `email.reason.<CODE>`; any other code reads `email.reason.unknown`. Codes only: the server keeps no reply text.
 */
export const KNOWN_RESULTS = [
  'CONNECT_FAILED',
  'TLS_FAILED',
  'PLAINTEXT_NOT_ALLOWED',
  'AUTH_FAILED',
  'SENDER_REFUSED',
  'RECIPIENT_REFUSED',
  'MESSAGE_REFUSED',
  'TEMPORARY_REFUSAL',
  'CONNECTION_LOST',
  'WORKER_STOPPED',
  'FORBIDDEN_ADDRESS',
  'UNRESOLVABLE',
  'NOT_ACTIVE',
  'EMAIL_OFF',
  'KIND_OFF',
  'ADDRESS_SUPPRESSED',
  'NOT_CONFIGURED',
  'SENDING_PAUSED',
  'RENDER_FAILED',
  'SECRET_UNAVAILABLE',
  'SENDER_INVALID',
  'UNKNOWN_PURPOSE',
] as const;

const KNOWN = new Set<string>(KNOWN_RESULTS);

/** The filter form: '' = any. Days are `YYYY-MM-DD` (Saudi days on the server). */
export interface EmailLogFilters {
  status: EmailStatus | '';
  purpose: EmailPurpose | '';
  from: string;
  to: string;
}

export const NO_LOG_FILTERS: EmailLogFilters = { status: '', purpose: '', from: '', to: '' };

/**
 * The filters the page opens with: the URL's `?status=` when it is a status of the contract (the E10 notice opens the
 * log on FAILED), else none. Anything else in the URL is ignored, never sent to the server.
 */
export function logFiltersFromSearch(search: string): EmailLogFilters {
  const status = readEmailLogStatus(search);
  const known = EMAIL_STATUSES.find((one) => one === status);
  return known ? { ...NO_LOG_FILTERS, status: known } : NO_LOG_FILTERS;
}

export function isLogFiltered(filters: EmailLogFilters): boolean {
  return filters.status !== '' || filters.purpose !== '' || filters.from !== '' || filters.to !== '';
}

/** The query of the first page (and, with `cursor`, of the next ones). Empty fields are left out. */
export function toLogQuery(filters: EmailLogFilters, limit: number, cursor?: string): EmailLogQuery {
  return {
    limit,
    ...(filters.status ? { status: filters.status } : {}),
    ...(filters.purpose ? { purpose: filters.purpose } : {}),
    ...(filters.from ? { from: filters.from } : {}),
    ...(filters.to ? { to: filters.to } : {}),
    ...(cursor ? { cursor } : {}),
  };
}

/** The server answers 400 `from` AFTER_TO: say it before asking. ISO days compare as text. */
export function validateLogFilters(filters: EmailLogFilters): { to?: 'after_to' } {
  return filters.from && filters.to && filters.from > filters.to ? { to: 'after_to' } : {};
}

/** A 400 of the log read that belongs under the date fields. */
export function logFilterRefusal(failure: ApiFailure): { to?: 'after_to' } | null {
  return failure.details.some(({ field, code }) => field === 'from' && code === 'AFTER_TO') ? { to: 'after_to' } : null;
}

/** One line of a mail's explanation: an i18n key under `email.` and the instant it names, if any. */
export interface ExplainLine {
  key: string;
  at?: string;
}

/** The sentence key of a `last_result` code. */
export function reasonKey(code: string | null | undefined): string {
  return code && KNOWN.has(code) ? `reason.${code}` : 'reason.unknown';
}

/**
 * What happened to a mail, in plain words (spec 17 §3, E10). QUEUED after a temporary refusal says when it is tried
 * again; FAILED after the last temporary refusal says that every attempt was refused; OUTCOME_UNKNOWN always says it
 * may have arrived. Never any server reply text (there is none to show).
 */
export function explainDelivery(entry: EmailLogEntry): ExplainLine[] {
  const result = entry.last_result;
  switch (entry.status) {
    case 'QUEUED': {
      if (!result) return [{ key: 'log.explain.queued' }];
      const lines: ExplainLine[] = [{ key: reasonKey(result) }];
      lines.push(entry.next_attempt_at ? { key: 'log.explain.retry_at', at: entry.next_attempt_at } : { key: 'log.explain.retry_soon' });
      return lines;
    }
    case 'SENDING':
      return [{ key: 'log.explain.sending' }];
    case 'SENT':
      return [entry.sent_at ? { key: 'log.explain.sent_at', at: entry.sent_at } : { key: 'log.explain.sent' }];
    case 'FAILED':
      return [{ key: result === 'TEMPORARY_REFUSAL' ? 'reason.TEMPORARY_REFUSAL_LAST' : reasonKey(result) }];
    case 'OUTCOME_UNKNOWN':
      return [{ key: result === 'WORKER_STOPPED' ? 'reason.WORKER_STOPPED' : 'reason.CONNECTION_LOST' }, { key: 'log.explain.unknown_help' }];
    case 'SKIPPED':
    case 'SUPPRESSED':
      return [{ key: result ? reasonKey(result) : entry.status === 'SUPPRESSED' ? 'reason.ADDRESS_SUPPRESSED' : 'reason.unknown' }];
    default:
      return [{ key: 'reason.unknown' }];
  }
}

/**
 * "Send again" is offered only where the server allows it (`resendable`: FAILED or OUTCOME_UNKNOWN, not a test mail,
 * not sent again before). The status and purpose are checked too, so an older answer never shows the button wrongly.
 */
export function mayResend(entry: EmailLogEntry): boolean {
  return entry.resendable && (entry.status === 'FAILED' || entry.status === 'OUTCOME_UNKNOWN') && entry.purpose !== 'TEST';
}

/**
 * The company's sending state: `paused` (the server refused the sign-in, AUTH_FAILED), `no_server`, `off`,
 * `unreachable`, or null when mail can leave.
 */
export type SendingKey = 'paused' | 'no_server' | 'off' | 'unreachable';

export function sendingKeyOf(settings: EmailSettings): SendingKey | null {
  const state = settings.smtp?.transport_state;
  if (state === 'AUTH_FAILED') return 'paused';
  if (!settings.smtp) return 'no_server';
  if (!settings.enabled) return 'off';
  if (state === 'UNREACHABLE') return 'unreachable';
  return null;
}

/**
 * While sending is paused, off or has no server, the server ends a new mail at once (FAILED SENDING_PAUSED /
 * NOT_CONFIGURED, or SKIPPED EMAIL_OFF, which can never be sent again). So "send again" waits for a fix there.
 */
export function resendMustWait(key: SendingKey | null): boolean {
  return key === 'paused' || key === 'no_server' || key === 'off';
}

export type LogRefusal = 'already_resent' | 'not_resendable' | 'not_found' | 'suppression_not_found' | 'member_not_found';

/** 409 `status` ALREADY_RESENT / NOT_RESENDABLE and 404 of "send again": one sentence each. */
export function resendRefusal(failure: ApiFailure): LogRefusal | null {
  const status = failure.details.find(({ field }) => field === 'status')?.code;
  if (status === 'ALREADY_RESENT') return 'already_resent';
  if (status === 'NOT_RESENDABLE') return 'not_resendable';
  if (failure.code === 'NOT_FOUND') return 'not_found';
  return null;
}

/** 404 of mark (not a member of the company any more) and of clear (nothing open any more). */
export function suppressionRefusal(failure: ApiFailure, action: 'mark' | 'clear'): LogRefusal | null {
  if (failure.code !== 'NOT_FOUND') return null;
  return action === 'mark' ? 'member_not_found' : 'suppression_not_found';
}

/** One member not mailed, with every open reason (the server lists one row per reason). */
export interface SuppressedMember {
  membershipId: string;
  employee: EmailSuppression['employee'];
  reasons: SuppressionReason[];
  /** The newest of his suppressions. */
  since: string;
}

/** Groups the rows per member, newest first (the server's order), reasons in a fixed order. */
export function suppressedMembers(items: readonly EmailSuppression[]): SuppressedMember[] {
  const members = new Map<string, SuppressedMember>();
  for (const item of items) {
    const known = members.get(item.membership_id);
    if (!known) {
      members.set(item.membership_id, { membershipId: item.membership_id, employee: item.employee, reasons: [item.reason], since: item.created_at });
      continue;
    }
    if (!known.reasons.includes(item.reason)) known.reasons.push(item.reason);
    if (item.created_at > known.since) known.since = item.created_at;
  }
  const order: SuppressionReason[] = ['HR_MARKED', 'PERMANENT_REFUSAL'];
  return [...members.values()].map((member) => ({ ...member, reasons: [...member.reasons].sort((a, b) => order.indexOf(a) - order.indexOf(b)) }));
}

/** The member's open rows after a mark: the server answers his open suppressions only. */
export function withMemberSuppressions(
  items: readonly EmailSuppression[],
  membershipId: string,
  his: readonly EmailSuppression[],
): EmailSuppression[] {
  return [...his, ...items.filter((item) => item.membership_id !== membershipId)];
}

/** HR has marked this member already: "stop e-mail" is not offered again. */
export function isMarked(items: readonly EmailSuppression[], membershipId: string): boolean {
  return items.some((item) => item.membership_id === membershipId && item.reason === 'HR_MARKED');
}
