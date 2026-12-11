import { TimerIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ErrorState, StatePanel } from '@/components/states';
import type { ApiFailure } from '@/lib/apiResult';

/**
 * A failed sign-in step. Too many attempts (429 RATE_LIMITED) is the "locked out" state: it says to
 * wait instead of offering an immediate retry that would only extend the block.
 */
export function AuthFailureState({
  failure,
  title,
  description,
  action,
  onRetry,
}: {
  failure: ApiFailure;
  title?: string;
  description?: ReactNode;
  action?: ReactNode;
  onRetry?: () => void;
}) {
  const { t } = useTranslation('auth');
  if (failure.code === 'RATE_LIMITED') {
    return (
      <StatePanel
        icon={TimerIcon}
        tone="warning"
        role="alert"
        title={t('locked.title')}
        description={t('locked.description')}
        actions={action}
      />
    );
  }
  return (
    <div className="flex flex-col gap-3">
      <ErrorState
        code={failure.code}
        requestId={failure.requestId}
        title={title}
        description={description}
        onRetry={onRetry}
      />
      {action ? <div className="flex justify-center">{action}</div> : null}
    </div>
  );
}
