import { FlaskConicalIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { Badge } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { isTrial, trialMonthOf, trialRefusalOf } from './trialModel';

/** "TRIAL" beside the status, on the run and in the list (icon shape + text, never colour alone). */
export function TrialBadge({ run }: { run: Pick<PayrollRun, 'is_trial'> }) {
  const { t } = usePayrollTranslation();
  if (!isTrial(run)) return null;
  return (
    <Badge tone="warning" icon={FlaskConicalIcon}>
      {t('trial.badge')}
    </Badge>
  );
}

/** On a trial run's page: what it is for, what it never does, and that it holds the month until it is deleted. */
export function TrialRunNote({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (!isTrial(run)) return null;
  return (
    <InlineMessage tone="warning" role="status" className="mb-4">
      <p className="font-semibold">{t('trial.noteTitle')}</p>
      <p>{t('trial.noteWhat')}</p>
      <p>{t('trial.noteSlot', { month: monthLabel(run.month) })}</p>
    </InlineMessage>
  );
}

/**
 * The sentence of a trial refusal (sending or skipping a trial run, a trial run after the first lock, a lock beside a
 * trial run); null for any other failure, which the caller shows as it always did.
 */
export function TrialRefusalMessage({ failure, run }: { failure: ApiFailure | null; run: Pick<PayrollRun, 'legal_entity_id'> }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const refusal = trialRefusalOf(failure);
  if (!refusal) return null;
  const month = trialMonthOf(failure);
  return (
    <InlineMessage tone="danger" role="alert">
      <p>{t(`trial.err.${refusal}`)}</p>
      {refusal === 'TRIAL_RUN_EXISTS' ? (
        <p>
          {month ? `${t('trial.err.trialMonth', { month: monthLabel(month) })} ` : null}
          <Link href={PAYROLL_PATHS.monthRuns({ entity: run.legal_entity_id, month })} className="font-medium underline underline-offset-4">
            {t('trial.err.openRuns')}
          </Link>
        </p>
      ) : null}
    </InlineMessage>
  );
}
