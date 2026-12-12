import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { NOTIFICATIONS_CHANGED_EVENT, notificationsApi } from './notificationsApi';

/** How often the bell asks for the unread count while the tab is visible. */
export const UNREAD_POLL_MS = 60_000;
/** After failures the wait doubles up to this (a down API is not hammered). */
export const UNREAD_POLL_MAX_MS = 5 * 60_000;

/**
 * The bell's unread count, polled politely: every minute while the tab is visible, paused while it is
 * hidden (one call when it comes back), backing off after errors, and stopped for good on 401/403 (the
 * session ended or the user may not read notifications: asking again would not help). Screens that
 * change read state fire `NOTIFICATIONS_CHANGED_EVENT` for an immediate refresh.
 * `null` = not known (loading or failed): the bell then shows no number rather than a wrong one.
 * `'forbidden'` = 403 (the user's roles lack `alerts.notification.read_own`): the bell hides itself.
 */
export function useUnreadCount(): number | null | 'forbidden' {
  const client = useApiClient();
  const [count, setCount] = useState<number | null | 'forbidden'>(null);

  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let delay = UNREAD_POLL_MS;
    let stopped = false;
    let inFlight = false;

    const schedule = () => {
      clearTimeout(timer);
      if (!active || stopped || document.hidden) return;
      timer = setTimeout(() => void poll(), delay);
    };

    let again = false;

    async function poll() {
      if (!active || stopped) return;
      if (inFlight) {
        // A change arrived while a count was on its way: that count may be stale, ask once more after it.
        again = true;
        return;
      }
      inFlight = true;
      again = false;
      try {
        const { data, response } = await notificationsApi.unreadCount(client);
        if (!active) return;
        if (response.ok && data && typeof data.unread === 'number') {
          setCount(data.unread);
          delay = UNREAD_POLL_MS;
        } else if (response.status === 401 || response.status === 403) {
          setCount(response.status === 403 ? 'forbidden' : null);
          stopped = true;
        } else {
          delay = Math.min(delay * 2, UNREAD_POLL_MAX_MS);
        }
      } catch {
        if (active) delay = Math.min(delay * 2, UNREAD_POLL_MAX_MS);
      } finally {
        inFlight = false;
      }
      if (again && active) {
        void poll();
        return;
      }
      schedule();
    }

    const onVisibility = () => {
      if (document.hidden) clearTimeout(timer);
      else void poll();
    };
    const onChanged = () => void poll();

    void poll();
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener(NOTIFICATIONS_CHANGED_EVENT, onChanged);
    return () => {
      active = false;
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener(NOTIFICATIONS_CHANGED_EVENT, onChanged);
    };
  }, [client]);

  return count;
}
