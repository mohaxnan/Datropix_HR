import { useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { Sar, useLineLabel } from '../payrollUi';
import { RunDrawer } from '../run/RunDrawer';
import { LineButton, RunLine } from '../run/RunLine';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type UnpaidMonth, type UnpaidRaise, amountsOf, isReplaced, keyOf, movedBy } from './unpaidRaisesModel';

export type LoadedUnpaidRaises = ReturnType<typeof useUnpaidRaises>;

/** Read again after every step of the run: what became of the months is as it is now. */
export function useUnpaidRaises(run: PayrollRun) {
  const client = useApiClient();
  return useApiLoad(() => payrollApi.unpaidRaises(client, run.id), [client, run.id, run.status, run.calculated_at]);
}

/** On the run page, before it is approved: how many raises were agreed for months that nobody pays. */
export function UnpaidRaisesLine({ raises, onOpen, deniedSaid = false }: { raises: LoadedUnpaidRaises; onOpen: () => void; /** Where it is decided, a reader who may not read the list is told so. */ deniedSaid?: boolean }) {
  const { t } = usePayrollTranslation();
  const { state, reload } = raises;
  if (state.status === 'loading') return null;
  if (state.status === 'failed') {
    if (state.failure.kind === 'denied' && !deniedSaid) return null;
    return (
      <RunLine tone="warning" actions={<LineButton onClick={reload}>{t('approval.retry')}</LineButton>}>
        {t('unpaidRaises.unread')}
      </RunLine>
    );
  }
  const count = state.data.items.length;
  if (count === 0) return null;
  return (
    <RunLine tone="warning" actions={<LineButton dialog onClick={onOpen}>{t('unpaidRaises.open')}</LineButton>}>
      {t('unpaidRaises.line', { count })}
    </RunLine>
  );
}

/** On the request itself, where the run is approved (q1132-1): the same line and panel. */
export function UnpaidRaisesOfRequest({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const raises = useUnpaidRaises(run);
  const labelOf = useLineLabel();
  const [open, setOpen] = useState(false);
  return (
    <div className="mt-4 empty:hidden">
      <UnpaidRaisesLine raises={raises} onOpen={() => setOpen(true)} deniedSaid />
      {open ? (
        <RunDrawer title={t('unpaidRaises.title')} onClose={() => setOpen(false)}>
          <UnpaidRaises raises={raises} labelOf={labelOf} />
        </RunDrawer>
      ) : null}
    </div>
  );
}

/** In its panel: who, from when it was agreed and from when it is paid, why not before, and what became of each month between. */
export function UnpaidRaises({ raises, labelOf }: { raises: LoadedUnpaidRaises; /** The name an allowance has in this run; its code when it is in no payslip of it. */ labelOf: (code: string) => string }) {
  const { t } = usePayrollTranslation();
  const { state, reload } = raises;
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">{t('unpaidRaises.about')}</p>
      {state.status === 'loading' ? <LoadingState lines={4} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' && state.data.items.length === 0 ? <p className="text-sm">{t('unpaidRaises.none')}</p> : null}
      {state.status === 'ready' && state.data.items.length > 0 ? (
        <ul className="flex flex-col gap-4">
          {state.data.items.map((one) => (
            <Raise key={keyOf(one)} one={one} replaced={isReplaced(one, state.data.items)} labelOf={labelOf} />
          ))}
        </ul>
      ) : null}
    </div>
  );
}

const OWN_LINE = { basic_salary: 'line.BASIC', housing_allowance: 'line.HOUSING', other_allowances: 'line.OTHER' } as const;

function Raise({ one, replaced, labelOf }: { one: UnpaidRaise; replaced: boolean; labelOf: (code: string) => string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  // Figures read left to right in Arabic too, as in "edit salary".
  const cell = 'py-1.5 ps-3 text-end rtl:text-start tabular-nums whitespace-nowrap';
  const nameOf = (field: string) => {
    if (field in OWN_LINE) return t(OWN_LINE[field as keyof typeof OWN_LINE]);
    const code = field.replace(/^allowance:/, '');
    const own = one.allowance_names?.find((name) => name.code === code);
    return own ? pick(own.name_ar, own.name_en) : labelOf(code);
  };
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm" data-unpaid-raise={one.employee.id}>
      <div>
        <h3 className="font-semibold wrap-anywhere">
          {pick(one.employee.full_name_ar, one.employee.full_name_en)}{' '}
          <bdi dir="ltr" className="font-mono text-sm font-normal text-muted-foreground">
            {one.employee.employee_code}
          </bdi>
        </h3>
        <p>{t('unpaidRaises.agreed', { date: dates.civil(one.agreed_from) })}</p>
        <p>{t('unpaidRaises.paid', { date: dates.civil(one.effective_from) })}</p>
      </div>
      {/* The list does not know an ordinary change recorded later for the same day: the amounts are only this raise's (q1132-4). */}
      {replaced ? <InlineMessage>{t('unpaidRaises.replaced')}</InlineMessage> : <p className="text-muted-foreground">{t('unpaidRaises.asRecorded')}</p>}
      <table data-own-rows="" className="w-full">
        <thead className="text-xs text-muted-foreground">
          <tr>
            <th scope="col" className="py-1.5 text-start font-normal">
              {t('editSalary.table.item')}
            </th>
            <th scope="col" className={`${cell} font-normal`}>
              {t('editSalary.table.before')}
            </th>
            <th scope="col" className={`${cell} font-normal`}>
              {t('editSalary.table.after')}
            </th>
          </tr>
        </thead>
        <tbody>
          {movedBy(one).map(({ field, before, after }) => (
            <tr key={field} className="border-t border-border">
              <th scope="row" className="py-1.5 text-start font-normal wrap-anywhere">
                {nameOf(field)}
              </th>
              <td className={`${cell} text-muted-foreground`}>
                <Sar halalas={Number(before ?? 0)} />
              </td>
              <td className={cell}>
                <Sar halalas={Number(after ?? 0)} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div>
        <p className="font-semibold">{t('unpaidRaises.why')}</p>
        <p className="wrap-anywhere">
          <bdi>{one.not_paid_reason}</bdi>
        </p>
      </div>
      <div>
        <p className="font-semibold">{t('unpaidRaises.months')}</p>
        {one.months.length > 0 ? (
          <ul className="mt-1 flex flex-col gap-1.5">
            {one.months.map((month) => (
              <Month key={month.month} month={month} />
            ))}
          </ul>
        ) : null}
        <p className="mt-1 text-xs text-muted-foreground">{t('unpaidRaises.onlyRuns')}</p>
      </div>
      <div className="text-muted-foreground">
        {one.reason ? (
          <p className="wrap-anywhere">
            {t('unpaidRaises.reason')}: <bdi>{one.reason}</bdi>
          </p>
        ) : null}
        <p>{one.recorded_by ? t('lateJoiners.by', { name: pick(one.recorded_by.full_name_ar, one.recorded_by.full_name_en), at: dates.instant(one.recorded_at) }) : dates.instant(one.recorded_at)}</p>
      </div>
      {one.history_event_id ? (
        <p>
          <Link href={PEOPLE_PATHS.employeeHistory(one.employee.id)} className="text-primary underline underline-offset-4">
            {t('unpaidRaises.history')}
          </Link>
        </p>
      ) : null}
    </li>
  );
}

function Month({ month }: { month: UnpaidMonth }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const amounts = amountsOf(month);
  return (
    <li data-month={month.month}>
      <span className="font-medium">{monthLabel(month.month)}:</span> {t(`unpaidRaises.state.${month.state}`)}
      {amounts ? (
        <span className="block text-muted-foreground">
          {t('unpaidRaises.agreedAmount')} <Sar halalas={amounts.agreed} unit />
          {t('common.comma')}
          {t('unpaidRaises.paidAmount')} <Sar halalas={amounts.paid} unit />
        </span>
      ) : null}
    </li>
  );
}
