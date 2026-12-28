import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useApiClient } from '@/lib/api';
import { cn } from '@/lib/utils';

/** Screens that change tasks fire this for an immediate badge refresh. */
export const TASKS_CHANGED_EVENT = 'datropix:tasks-changed';
const POLL_MS = 60_000;
const CAP = 99;

/**
 * The «المهام» menu badge (spec 11 §9.1): my overdue + due today (`nav_badge` of `GET /v1/tasks/summary`),
 * «99+» at most. Polled every minute while the tab is visible; stops on 401/403; shows nothing when 0 or
 * unknown. Lives in the shell, so it imports nothing from the tasks module (bundle budget).
 */
export function TaskNavBadge({ closed = false }: { /** On an icon alone (the closed navigation): a dot, the number for screen readers. */ closed?: boolean }) {
  const { t } = useTranslation();
  const client = useApiClient();
  const [count, setCount] = useState<number | null>(null);

  useEffect(() => {
    let active = true;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function poll() {
      clearTimeout(timer);
      if (!active || stopped) return;
      try {
        const { data, response } = await client.GET('/v1/tasks/summary');
        if (!active) return;
        if (response.ok && data && typeof data.nav_badge === 'number') setCount(data.nav_badge);
        else if (response.status === 401 || response.status === 403) {
          stopped = true;
          setCount(null);
        }
      } catch {
        // Network trouble: keep the last number, try again later.
      }
      if (active && !stopped && !document.hidden) timer = setTimeout(() => void poll(), POLL_MS);
    }
    const onVisibility = () => {
      if (!document.hidden) void poll();
    };
    const onChanged = () => void poll();
    void poll();
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener(TASKS_CHANGED_EVENT, onChanged);
    return () => {
      active = false;
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener(TASKS_CHANGED_EVENT, onChanged);
    };
  }, [client]);

  if (!count) return null;
  const shown = count > CAP ? `${CAP}+` : String(count);
  return (
    <span
      className={cn(
        'rounded-badge',
        closed
          ? 'absolute end-1 top-1 size-2 bg-destructive'
          : 'ms-auto inline-flex min-w-6 items-center justify-center bg-chip-danger px-1.5 text-xs font-semibold tabular-nums text-danger-fg',
      )}
    >
      {closed ? null : <span aria-hidden="true">{shown}</span>}
      <span className="sr-only">{t('nav.tasksBadge', { n: shown })}</span>
    </span>
  );
}
