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
 * fields by the form; this says what happened overall. `denied` = the sentence that names the
 * missing right (the server's 403 does not say which one).
 */
export function SaveFailureMessage({ failure, denied }: { failure: ApiFailure; denied?: string }) {
  const { t } = useTranslation();
  const text =
    failure.kind === 'unauthenticated'
      ? t('save.sessionEnded')
      : failure.kind === 'denied'
        ? // A plain 403 says which right is missing when the caller knows it; one with a reason keeps the general text.
          denied && failure.details.length === 0
          ? denied
          : t('save.notAllowed')
        : failure.code === 'VALIDATION_FAILED'
          ? t('save.failed')
          : t(`error.codes.${failure.code}`, { defaultValue: t('save.failed') });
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
