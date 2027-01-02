import { useEffect, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { PERMISSION } from '@/lib/permissions';
import { useMonthLabel } from '@/modules/time/timeUi';
import { sheetApi } from '@/modules/time/sheet/sheetApi';
import type { SheetDifference } from '@/modules/time/sheet/sheetTypes';
import { useSheetText } from '@/modules/time/sheet/sheetUi';
import { useSheetTranslation } from '@/modules/time/sheet/useSheetTranslation';
import type { PayslipAttendance } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';
import { useRecordRights } from './groupRights';

type Paid = PayslipAttendance['differences'][number];

/**
 * Payslip (walk 10, s1): the line of an attendance difference opens its days, each with what it was, what it is and why,
 * not only the month. Read when opened, and only for whoever may read the attendance sheet (the server decides again).
 */
export function PaidDifferenceDays({ differences }: { differences: readonly Paid[] }) {
  const { can } = useRecordRights();
  const shown = differences.filter(({ amount, by_hand, difference_ids }) => (amount !== 0 || !!by_hand) && difference_ids.length > 0);
  if (shown.length === 0 || !(can(PERMISSION.timeSheetReview) || can(PERMISSION.timeSheetManage))) return null;
  return (
    <>
      {shown.map((paid) => (
        <MonthDays key={paid.month} paid={paid} />
      ))}
    </>
  );
}

function MonthDays({ paid }: { paid: Paid }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const [opened, setOpened] = useState(false);
  return (
    <details className="text-xs" onToggle={(event) => setOpened(event.currentTarget.open)}>
      <summary className="cursor-pointer rounded-input py-1 font-medium text-primary outline-none focus-visible:ring-2 focus-visible:ring-ring">
        {t('fact.differenceDays', { month: monthLabel(paid.month), count: paid.difference_ids.length })}
      </summary>
      {opened ? <Days ids={paid.difference_ids} /> : null}
    </details>
  );
}

function Days({ ids }: { ids: readonly string[] }) {
  const client = useApiClient();
  const [state, setState] = useState<{ status: 'loading' } | { status: 'failed'; failure: ApiFailure } | { status: 'ready'; items: SheetDifference[] }>({ status: 'loading' });
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    let alive = true;
    void Promise.all(ids.map((id) => callApi(() => sheetApi.difference(client, id)))).then((outcomes: CallOutcome<SheetDifference>[]) => {
      if (!alive) return;
      const failed = outcomes.find((outcome) => !outcome.ok);
      setState(failed && !failed.ok ? { status: 'failed', failure: failed.failure } : { status: 'ready', items: outcomes.flatMap((outcome) => (outcome.ok ? [outcome.data] : [])) });
    });
    return () => {
      alive = false;
    };
  }, [client, ids, asked]);
  if (state.status === 'loading') return <LoadingState lines={2} />;
  if (state.status === 'failed') {
    return (
      <ApiFailureState
        failure={state.failure}
        headingLevel={3}
        onRetry={() => {
          setState({ status: 'loading' });
          setAsked((n) => n + 1);
        }}
      />
    );
  }
  return (
    <ul className="mt-1 flex flex-col gap-2 border-s-2 border-border ps-3">
      {state.items.map((item) => (
        <Day key={item.id} item={item} />
      ))}
    </ul>
  );
}

function Day({ item }: { item: SheetDifference }) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  return (
    <li className="flex flex-col gap-0.5">
      <span className="font-medium">{text.day(item.work_date)}</span>
      <span>{t('diff.was', { value: text.dayValue(item.before) })}</span>
      <span>{t('diff.now', { value: text.dayValue(item.after) })}</span>
      <span className="text-muted-foreground">{t(`diff.cause.${item.cause}`, { defaultValue: t('diff.cause.other') })}</span>
      {item.reason ? <span className="break-words text-muted-foreground">{t('row.reason', { reason: item.reason })}</span> : null}
    </li>
  );
}
