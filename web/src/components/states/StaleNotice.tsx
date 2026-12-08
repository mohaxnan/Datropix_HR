import { ClockIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';

export interface StaleNoticeProps {
  /** Contract `Timestamp` (UTC instant) of the last successful refresh / sync. */
  asOf: string;
  onRefresh?: () => void;
  className?: string;
}

/**
 * Shown above data that may be out of date (e.g. a copy synced from an external system):
 * "Data as of …" in the user's calendar and Saudi time, with an optional refresh.
 */
export function StaleNotice({ asOf, onRefresh, className }: StaleNoticeProps) {
  const { t } = useTranslation();
  const formatDate = useDateFormatters();
  return (
    <div
      role="status"
      className={cn(
        'flex flex-wrap items-center gap-2 rounded-card border border-warning-border bg-warning-bg px-4 py-2 text-sm text-warning-fg',
        className,
      )}
    >
      <ClockIcon aria-hidden="true" className="size-4 shrink-0" />
      <span className="flex-1">
        {t('state.stale.asOf', { time: formatDate.instant(asOf) })}
      </span>
      {onRefresh ? (
        <Button variant="outline" size="sm" onClick={onRefresh}>
          {t('state.stale.refresh')}
        </Button>
      ) : null}
    </div>
  );
}
