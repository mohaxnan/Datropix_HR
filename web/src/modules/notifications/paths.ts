/** Notifications screens (T-0130 web). */
export const NOTIFICATIONS_PATHS = {
  /** Every notification of the signed-in user, unread first. `?unread=1` keeps the "unread" filter. */
  list: '/notifications',
  /** HR: lead days and wait thresholds of the daily alert scan. */
  settings: '/admin/alerts',
  /** HR: the company's notice e-mail settings and test mail (T-0173 S4, `alerts.email.manage`). */
  email: '/admin/email',
  /** HR: the mail log, "send again" and the people who get no e-mail (T-0173 S4, `alerts.email.manage`). */
  emailLog: '/admin/email/log',
  /** The signed-in person's own e-mail choices (T-0173 S5). */
  myEmail: '/me/email',
} as const;

/** `?status=` of the mail log: the status filter the page opens with (T-0173 E10 notice: `FAILED`). */
export const EMAIL_LOG_STATUS_PARAM = 'status';

/** The mail log opened on one delivery status, e.g. `/admin/email/log?status=FAILED`. */
export function emailLogWithStatus(status: string): string {
  return `${NOTIFICATIONS_PATHS.emailLog}?${new URLSearchParams({ [EMAIL_LOG_STATUS_PARAM]: status }).toString()}`;
}

/** The mail log's `?status=` as written in the URL ('' when absent); the page keeps only a status it knows. */
export function readEmailLogStatus(search: string): string {
  return new URLSearchParams(search).get(EMAIL_LOG_STATUS_PARAM) ?? '';
}

/** `?unread=1` → the "unread only" filter. */
export function readUnreadFilter(search: string): boolean {
  return new URLSearchParams(search).get('unread') === '1';
}
