import { Suspense, lazy } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { loansApi } from '@/modules/loans/loansApi';
import { useMeTranslation } from './useMeTranslation';

/** With the words of the loans: they load only when a loan waits for his answer. */
const ConsentWaiting = lazy(() => import('@/modules/loans/ConsentWaiting').then((module) => ({ default: module.ConsentWaiting })));

/**
 * Above the cards of my home: my loans that wait for my yes or no to the deduction (T-0228). Nothing when none does, or
 * when I may not read loans; a failed read is said, so that a waiting question is never hidden.
 */
export function MyLoanQuestions({ employeeId }: { employeeId: string }) {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => loansApi.list(client, { employee_id: employeeId }), [client, employeeId]);
  if (state.status === 'loading') return null;
  if (state.status === 'failed') {
    if (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND') return null;
    return (
      <InlineMessage className="mb-4">
        {t('loans.unknown')}{' '}
        <button type="button" className="underline underline-offset-4" onClick={reload}>
          {t('loans.check')}
        </button>
      </InlineMessage>
    );
  }
  if (!state.data.items.some((loan) => loan.consent_check?.state === 'MISSING')) return null;
  return (
    <Suspense fallback={null}>
      <ConsentWaiting loans={state.data.items} />
    </Suspense>
  );
}
