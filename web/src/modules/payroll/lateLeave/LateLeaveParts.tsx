import { HourglassIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { WarningLink } from '../payrollUi';
import { DifferenceSums } from '../waiting/OpenDifferences';
import type { LateLeaveSum } from './lateLeaveModel';
import { usePayrunTranslation } from '../usePayrunTranslation';

// Where the list of late unpaid leave is pointed at (T-0294): on the page of the runs and in the check of a month.

const ONE = { limit: 1 };

/** On the payroll page: how many payslips wait for an answer. Nothing when there are none; one that failed says so without a number. */
export function LateLeaveLine() {
  const { t: late } = usePayrunTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => payrollApi.lateUnpaidLeave(client, ONE), [client]);
  // A server without the list has nothing to say about it.
  if (state.status === 'loading' || (state.status === 'failed' && (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND'))) return null;
  const count = state.status === 'ready' ? state.data.sum.count : null;
  if (count === 0) return null;
  return <WarningLink href={PAYROLL_PATHS.lateUnpaidLeave()}>{count === null ? late('lateLeave.lineUnknown') : late('lateLeave.line', { count })}</WarningLink>;
}

/** The check of a month: those of earlier months of the legal entity. They stop nothing. */
export function MonthLateLeave({ sum, entity }: { sum: LateLeaveSum | undefined; entity: string }) {
  const { t: late } = usePayrunTranslation();
  if (!sum || sum.count === 0) return null;
  return (
    <section aria-labelledby="month-late-leave" className="mb-6">
      <h3 id="month-late-leave" className="mb-2 flex items-center gap-2 font-semibold">
        <HourglassIcon className="size-5 shrink-0 text-warning-fg" aria-hidden="true" />
        {late('lateLeave.title')}
      </h3>
      <p className="mb-3 text-sm text-muted-foreground">{late('lateLeave.monthHint')}</p>
      <DifferenceSums sum={sum} byHand={late('lateLeave.byHand')} />
      <p className="text-sm">
        <Link href={PAYROLL_PATHS.lateUnpaidLeave({ entity })} className="text-primary underline-offset-4 hover:underline">
          {late('lateLeave.all')}
        </Link>
      </p>
    </section>
  );
}
