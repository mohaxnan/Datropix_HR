import { InboxIcon, LoaderCircleIcon, LockIcon, RefreshCwIcon, TriangleAlertIcon, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import { StatePanel } from './StatePanel';
import { errorMessageKey } from './errorMessage';

interface CommonProps {
  headingLevel?: 2 | 3;
  className?: string;
}

export interface LoadingStateProps {
  /** Number of skeleton lines (roughly the shape of what is loading). */
  lines?: number;
  /** Announced to screen readers; defaults to "Loading data…". */
  label?: string;
  className?: string;
}

/**
 * Skeleton while data loads (design-system.md §1.3). Announced once as a polite status; the shapes are
 * hidden from assistive tech. The pulse stops for users who prefer reduced motion.
 */
export function LoadingState({ lines = 3, label, className }: LoadingStateProps) {
  const { t } = useTranslation();
  return (
    <div role="status" aria-live="polite" aria-busy="true" className={cn('flex flex-col gap-3', className)}>
      <span className="sr-only">{label ?? t('state.loading')}</span>
      <div aria-hidden="true" className="flex flex-col gap-3" data-testid="loading-skeleton">
        {Array.from({ length: Math.max(1, lines) }, (_, index) => (
          <div
            key={index}
            className={cn(
              'h-4 rounded-input bg-muted animate-pulse motion-reduce:animate-none',
              index === 0 ? 'w-1/3' : index % 2 === 0 ? 'w-2/3' : 'w-full',
            )}
          />
        ))}
      </div>
    </div>
  );
}

/** A turning sign with a word, in the middle: for a page that says so while it loads (the pay components, as in the approved design). */
export function LoadingSpinner({ className }: { className?: string }) {
  const { t } = useTranslation();
  return (
    <div role="status" aria-live="polite" aria-busy="true" className={cn('flex flex-col items-center gap-2 py-10 text-sm text-muted-foreground', className)}>
      <LoaderCircleIcon aria-hidden="true" className="size-6 animate-spin text-primary motion-reduce:animate-none" />
      <span>{t('state.loadingShort')}</span>
    </div>
  );
}

export interface EmptyStateProps extends CommonProps {
  title?: string;
  /** What the user can do next (design-system.md: "empty = what to do next"). */
  description?: ReactNode;
  action?: ReactNode;
  icon?: LucideIcon;
}

export function EmptyState({ title, description, action, icon = InboxIcon, headingLevel, className }: EmptyStateProps) {
  const { t } = useTranslation();
  return (
    <StatePanel
      icon={icon}
      title={title ?? t('state.empty.title')}
      description={description ?? t('state.empty.description')}
      actions={action}
      headingLevel={headingLevel}
      className={className}
    />
  );
}

export interface ErrorStateProps extends CommonProps {
  /** Contract `ErrorCode` (or `NETWORK`): picks the translated explanation. */
  code?: string | null;
  /** `error.request_id` of the response, shown so the user can quote it to support. */
  requestId?: string | null;
  onRetry?: () => void;
  title?: string;
  description?: ReactNode;
}

/** What happened + how to recover (retry), and a support reference when the server gave one. */
export function ErrorState({ code, requestId, onRetry, title, description, headingLevel, className }: ErrorStateProps) {
  const { t } = useTranslation();
  return (
    <StatePanel
      icon={TriangleAlertIcon}
      tone="danger"
      role="alert"
      title={title ?? t('state.error.title')}
      description={description ?? t(errorMessageKey(code))}
      headingLevel={headingLevel}
      className={className}
      actions={
        onRetry ? (
          <Button variant="outline" onClick={onRetry}>
            <RefreshCwIcon aria-hidden="true" />
            {t('state.error.retry')}
          </Button>
        ) : null
      }
    >
      {requestId ? (
        <p className="text-xs text-muted-foreground">
          {t('state.error.reference')}{' '}
          <bdi dir="ltr" className="font-mono select-all">
            {requestId}
          </bdi>
        </p>
      ) : null}
    </StatePanel>
  );
}

export interface DeniedStateProps extends CommonProps {
  title?: string;
  description?: ReactNode;
  action?: ReactNode;
}

/** The user is signed in but lacks the permission (HTTP 403). Never reveals what the page contains. */
export function DeniedState({ title, description, action, headingLevel, className }: DeniedStateProps) {
  const { t } = useTranslation();
  return (
    <StatePanel
      icon={LockIcon}
      tone="warning"
      title={title ?? t('state.denied.title')}
      description={description ?? t('state.denied.description')}
      actions={action}
      headingLevel={headingLevel}
      className={className}
    />
  );
}
