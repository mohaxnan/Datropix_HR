import { CheckIcon, LoaderIcon, type LucideIcon, RefreshCwIcon, TriangleAlertIcon, XIcon } from 'lucide-react';
import { useState } from 'react';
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

/** A different icon shape per state, so the state never relies on colour alone (WCAG 1.4.1). */
const icon: Record<ApiHealthState, { Icon: LucideIcon; className?: string }> = {
  checking: { Icon: LoaderIcon, className: 'animate-spin motion-reduce:animate-none' },
  ok: { Icon: CheckIcon },
  degraded: { Icon: TriangleAlertIcon },
  down: { Icon: XIcon },
};

/**
 * Shell indicator of the connection to the API (via the generated client). Colour is never the only
 * signal: each state has its own icon shape at every width, and the state text (visually hidden on
 * small screens) is always read by screen readers.
 */
export function ApiStatus() {
  const { t } = useTranslation();
  const { state, manualRecheck } = useApiHealth(useApiClient());
  // Keep the re-check button mounted while it has focus, so focus never drops to <body> when the
  // state turns `ok` after a re-check (WCAG 2.4.3). It disappears once focus moves away.
  const [buttonFocused, setButtonFocused] = useState(false);
  const showRecheck = state === 'down' || state === 'degraded' || buttonFocused;
  const { Icon, className: iconClassName } = icon[state];
  return (
    <div className="flex items-center gap-1">
      <span
        role="status"
        data-state={state}
        className={cn('inline-flex items-center gap-1 rounded-badge border px-2 py-0.5 text-xs font-medium', tone[state])}
      >
        <Icon aria-hidden="true" data-icon={state} className={cn('size-3.5 shrink-0', iconClassName)} />
        <span className="sr-only">{t('apiStatus.label')}</span>{' '}
        <span className="sr-only sm:not-sr-only">{t(`apiStatus.${state}`)}</span>
      </span>
      {showRecheck ? (
        <Button
          variant="ghost"
          size="icon"
          title={t('apiStatus.recheck')}
          onClick={manualRecheck}
          onFocus={() => setButtonFocused(true)}
          onBlur={() => setButtonFocused(false)}
        >
          <RefreshCwIcon aria-hidden="true" />
          <span className="sr-only">{t('apiStatus.recheck')}</span>
        </Button>
      ) : null}
    </div>
  );
}
