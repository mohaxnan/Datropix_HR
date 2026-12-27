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

/** `?unread=1` → the "unread only" filter. */
export function readUnreadFilter(search: string): boolean {
  return new URLSearchParams(search).get('unread') === '1';
}
