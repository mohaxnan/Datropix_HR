/** Notifications screens (T-0130 web). */
export const NOTIFICATIONS_PATHS = {
  /** Every notification of the signed-in user, unread first. `?unread=1` keeps the "unread" filter. */
  list: '/notifications',
  /** HR: lead days and wait thresholds of the daily alert scan. */
  settings: '/admin/alerts',
} as const;

/** `?unread=1` → the "unread only" filter. */
export function readUnreadFilter(search: string): boolean {
  return new URLSearchParams(search).get('unread') === '1';
}
