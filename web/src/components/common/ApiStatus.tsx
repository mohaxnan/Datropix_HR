import { RefreshCwIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiHealthState, useApiHealth } from '@/lib/apiHealth';
import { cn } from '@/lib/utils';

const tone: Record<ApiHealthState, string> = {
  checking: 'border-border bg-muted text-muted-foreground',
  ok: 'border-success-border bg-success-bg text-success-fg',
  degraded: 'border-warning-border bg-warning-bg text-warning-fg',
  down: 'border-danger-border bg-danger-bg text-danger-fg',
};

/**
 * Shell indicator of the connection to the API (via the generated client). Colour is never the only
 * signal: the state is always in text (visually hidden on small screens, still read by screen readers).
 */
export function ApiStatus() {
  const { t } = useTranslation();
  const { state, recheck } = useApiHealth(useApiClient());
  return (
    <div className="flex items-center gap-1">
      <span
        role="status"
        data-state={state}
        className={cn('inline-flex items-center gap-2 rounded-badge border px-2 py-0.5 text-xs font-medium', tone[state])}
      >
        <span aria-hidden="true" className="size-2 rounded-badge bg-current" />
        <span className="sr-only">{t('apiStatus.label')}</span>{' '}
        <span className="sr-only sm:not-sr-only">{t(`apiStatus.${state}`)}</span>
      </span>
      {state === 'down' || state === 'degraded' ? (
        <Button variant="ghost" size="icon" onClick={recheck}>
          <RefreshCwIcon aria-hidden="true" />
          <span className="sr-only">{t('apiStatus.recheck')}</span>
        </Button>
      ) : null}
    </div>
  );
}
