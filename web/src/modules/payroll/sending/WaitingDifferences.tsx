import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun, RunAttendance, WaitingDifference } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { DifferenceConsentDialog, consentRefusal } from './ConsentDialogs';

const keyOf = ({ employee, month, amount }: Pick<WaitingDifference, 'employee' | 'month' | 'amount'>) => `${employee.id}|${month}|${amount}`;

/**
 * Attendance differences against employees that this run does not take: why each waits, and the date of the written
 * consent. The run can be sent without them; they are not lost.
 */
export function WaitingDifferences({
  run,
  items,
  editable,
  onRun,
  onStale,
}: {
  run: PayrollRun;
  items: readonly WaitingDifference[];
  editable: boolean;
  /** The run after a date was recorded: it has to be calculated again. */
  onRun: (run: PayrollRun) => void;
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const [asking, setAsking] = useState<WaitingDifference | null>(null);
  /** Recorded since the last calculation: the run still shows them as waiting. */
  const [recorded, setRecorded] = useState<{ at: string | null; keys: ReadonlySet<string> }>({ at: null, keys: new Set() });
  const isRecorded = (item: WaitingDifference) => recorded.at === run.calculated_at && recorded.keys.has(keyOf(item));
  const nameOf = ({ employee }: WaitingDifference) => pick(employee.full_name_ar, employee.full_name_en);
  if (items.length === 0) return null;
  return (
    <InlineMessage tone="warning">
      <p className="font-semibold">{t('waiting.title', { count: items.length })}</p>
      <p>{t('waiting.meanwhile')}</p>
      <ul className="mt-2 flex flex-col divide-y divide-warning-border">
        {items.map((item) => (
          <li key={keyOf(item)} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 py-2">
            <div>
              <p>
                <span className="font-medium">{nameOf(item)}</span> · {t('runAttendance.difference', { month: monthLabel(item.month) })} · <Sar halalas={Math.abs(item.amount)} unit />
              </p>
              <p className="text-xs">{t(isRecorded(item) ? 'waiting.recorded' : item.reason === 'ART_93_HALF_WAGE_CAP' ? 'waiting.noRoom' : 'waiting.noConsent')}</p>
            </div>
            {editable && item.reason === 'CONSENT_MISSING' && !isRecorded(item) ? (
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setAsking(item)}>
                {t('consent.open')} <span className="sr-only">({nameOf(item)})</span>
              </Button>
            ) : null}
          </li>
        ))}
      </ul>
      {asking ? (
        <DifferenceConsentDialog
          run={run}
          difference={asking}
          name={nameOf(asking)}
          onClose={() => setAsking(null)}
          onRefused={onStale}
          onSaved={(next) => {
            setRecorded((prev) => ({ at: run.calculated_at, keys: new Set([...(prev.at === run.calculated_at ? prev.keys : []), keyOf(asking)]) }));
            setAsking(null);
            onRun(next);
          }}
        />
      ) : null}
    </InlineMessage>
  );
}

/** Beside a difference that is taken with his consent: its date, and the way to take a wrong record back. */
export function ConsentDate({
  run,
  difference,
  editable,
  onRun,
  onStale,
}: {
  run: PayrollRun;
  difference: RunAttendance['differences'][number];
  editable: boolean;
  onRun: (run: PayrollRun) => void;
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  if (!difference.consent_on) return null;
  const why = failure ? consentRefusal(failure.details) : null;
  async function takeBack() {
    setBusy(true);
    setFailure(null);
    const { employee, month, amount } = difference;
    const outcome = await callApi<PayrollRun>(() => payrollApi.differenceConsent(client, run.id, { employee_id: employee.id, month, amount, consent_on: null }));
    setBusy(false);
    if (outcome.ok) return onRun(outcome.data);
    setFailure(outcome.failure);
    if (consentRefusal(outcome.failure.details)) onStale();
  }
  return (
    <span className="block w-full text-xs text-muted-foreground">
      {t('consent.given', { date: dates.civil(difference.consent_on) })}{' '}
      {editable ? (
        <button type="button" className="underline underline-offset-4" disabled={busy} onClick={() => void takeBack()}>
          {t('consent.takeBack')}
        </button>
      ) : null}
      {why ? <span role="alert" className="block text-danger-fg">{t(why)}</span> : failure ? <SaveFailureMessage failure={failure} denied={t('amountsRight.deniedBoth')} /> : null}
    </span>
  );
}
