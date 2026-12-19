import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { formatSar } from '@/modules/payroll/payrollModel';
import { loansApi } from './loansApi';
import { percentOf, refusedWith } from './loansModel';
import { useMonthLabel } from './loansUi';
import type { LoanConsentAnswer, LoanConsentCheck } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

/** His answers with their days and the figures he saw, the last one first. */
export function AnswerList({ answers, own }: { answers: readonly LoanConsentAnswer[]; own: boolean }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  if (answers.length === 0) return null;
  return (
    <ul aria-label={t(own ? 'consent.answers.mine' : 'consent.answers.his')} className="flex flex-col gap-1">
      {answers.map(({ answer, answered_at, figures }) => (
        <li key={answered_at}>
          {t(`consent.answers.${answer}.${figures.together === null || figures.share_bp === null ? 'shareOnly' : own ? 'own' : 'staff'}`, {
            band: t(`consent.band.${figures.share_band}`),
            date: dates.instant(answered_at),
            installment: formatSar(figures.installment),
            together: figures.together === null ? '' : formatSar(figures.together),
            month: monthLabel(figures.month),
            share: percentOf(figures.share_bp),
          })}
        </li>
      ))}
    </ul>
  );
}

/** On the page of the loan: what he answered, or that he has not yet (T-0228). */
export function ConsentAnswers({ loanId, state, own, revision }: { loanId: string; state: LoanConsentCheck['state']; own: boolean; revision: number }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const load = useApiLoad(() => loansApi.consent(client, loanId), [client, loanId, state, revision]);
  if (load.state.status === 'loading') return null;
  if (load.state.status === 'failed') {
    return (
      <p>
        {t('consent.answers.failed')}{' '}
        <button type="button" className="underline underline-offset-4" onClick={load.reload}>
          {t('detail.ownerRetry')}
        </button>
      </p>
    );
  }
  const { answers } = load.state.data;
  return (
    <>
      {state === 'MISSING' && (answers.length > 0 || !own) ? (
        <p>{t(answers.length > 0 ? `consent.answers.outdated.${own ? 'own' : 'staff'}` : 'consent.answers.none')}</p>
      ) : null}
      <AnswerList answers={answers} own={own} />
    </>
  );
}

const REFUSALS = ['NO_ACCOUNT', 'NOT_ASKED', 'OWN_LOAN'] as const;

/**
 * HR asks the employee for his answer: he gets a notice, at most one a day for a loan. There is no way to answer for him.
 * `onChanged`: the question is settled already, the loan should be read again.
 */
export function AskConsent({ loanId, name, onChanged }: { loanId: string; name: string; onChanged: () => void }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function ask() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => loansApi.askConsent(client, loanId));
    setBusy(false);
    if (outcome.ok) return setSaid('consent.askHim.done');
    const code = refusedWith(outcome.failure, REFUSALS);
    if (!code) return setFailure(outcome.failure);
    setSaid(`consent.askHim.refused.${code}`);
    if (code === 'NOT_ASKED') onChanged();
  }

  return (
    <>
      <div role="status" className="empty:hidden">
        {said ? <p className="font-medium">{t(said)}</p> : null}
      </div>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      {said ? null : (
        <Button type="button" size="sm" className="self-start max-sm:h-11" disabled={busy} onClick={() => void ask()}>
          {t(busy ? 'consent.askHim.busy' : 'consent.askHim.open')} <span className="sr-only">({name})</span>
        </Button>
      )}
    </>
  );
}
