import { useTranslation } from 'react-i18next';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { DeniedState, ErrorState } from './states';

/**
 * The state for a failed LOAD: 403 → denied (no data, no counts), anything else → error with retry
 * and the request reference. 401 is an error with the "session ended" text until the sign-in
 * dialog exists (identity, T-0093 / T-0096 part B).
 */
export function ApiFailureState({
  failure,
  onRetry,
  headingLevel,
}: {
  failure: ApiFailure;
  onRetry?: () => void;
  headingLevel?: 2 | 3;
}) {
  if (failure.kind === 'denied') return <DeniedState headingLevel={headingLevel} />;
  return (
    <ErrorState code={failure.code} requestId={failure.requestId} onRetry={onRetry} headingLevel={headingLevel} />
  );
}

/**
 * The inline alert for a failed SAVE (values stay in the form). Field errors are shown under their
 * fields by the form; this says what happened overall.
 */
export function SaveFailureMessage({ failure }: { failure: ApiFailure }) {
  const { t } = useTranslation();
  const text =
    failure.kind === 'unauthenticated'
      ? t('admin:common.sessionEnded')
      : failure.kind === 'denied'
        ? t('admin:common.notAllowed')
        : failure.code === 'VALIDATION_FAILED'
          ? t('admin:common.saveFailed')
          : t(`error.codes.${failure.code}`, { defaultValue: t('admin:common.saveFailed') });
  return (
    <InlineMessage tone="danger" role="alert">
      <p>{text}</p>
      {failure.requestId ? (
        <p className="mt-1 text-xs">
          {t('state.error.reference')}{' '}
          <bdi dir="ltr" className="font-mono select-all">
            {failure.requestId}
          </bdi>
        </p>
      ) : null}
    </InlineMessage>
  );
}
