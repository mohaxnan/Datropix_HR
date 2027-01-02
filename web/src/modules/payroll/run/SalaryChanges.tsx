import { useId } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { payrollApi } from '../payrollApi';
import type { Payslip } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type SalaryChangeOfMonth, recordsOf } from './changesInMonth';

/**
 * The changes of his pay inside the month behind an item (T-0280 S7): from which day, from how much to how much, and who entered
 * it. The amounts are those the payslip was calculated with. Who entered it comes only with the one payslip, so it is read here.
 */
export function SalaryChanges({ runId, payslip, changes, labelOf }: { runId: string; payslip: Payslip; changes: readonly SalaryChangeOfMonth[]; labelOf: (code: string) => string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const pick = usePick();
  const heading = useId();
  const { state, reload } = useApiLoad(() => payrollApi.getPayslip(client, runId, payslip.employee_id), [client, runId, payslip.employee_id]);
  const nameOf = ({ code, name_ar, name_en }: SalaryChangeOfMonth['items'][number]) => (name_ar ? pick(name_ar, name_en ?? '') : labelOf(code));
  // Figures read left to right in Arabic too, as in "edit salary".
  const cell = 'py-1.5 ps-3 text-end rtl:text-start tabular-nums whitespace-nowrap';

  return (
    <section aria-labelledby={heading} className="flex flex-col gap-3 text-sm">
      <h3 id={heading} className="font-semibold">
        {t('salaryChanges.title')}
      </h3>
      <ol className="flex flex-col gap-3">
        {changes.map((change, index) => (
          <li key={change.effective_from} className="flex flex-col gap-2 rounded-card border border-border px-3.5 py-3" data-salary-change={change.effective_from}>
            <p className="font-semibold">{t('salaryChanges.from', { date: dates.civil(change.effective_from) })}</p>
            <p className="text-muted-foreground">{t(index > 0 ? 'salaryChanges.daysSince' : 'salaryChanges.daysBefore', { days: t('payslip.days', { count: change.days }) })}</p>
            {change.days_without_contract > 0 ? <p className="text-muted-foreground">{t('salaryChanges.noContract', { days: t('payslip.days', { count: change.days_without_contract }) })}</p> : null}
            <table data-own-rows="" className="w-full">
              <thead className="text-xs text-muted-foreground">
                <tr>
                  <th scope="col" className="py-1.5 text-start font-normal">
                    {t('editSalary.table.item')}
                  </th>
                  <th scope="col" className={cn(cell, 'font-normal')}>
                    {t('editSalary.table.before')}
                  </th>
                  <th scope="col" className={cn(cell, 'font-normal')}>
                    {t('editSalary.table.after')}
                  </th>
                </tr>
              </thead>
              <tbody>
                {change.items.map((item) => (
                  <tr key={item.code} className="border-t border-border">
                    <th scope="row" className="py-1.5 text-start font-normal wrap-anywhere">
                      {nameOf(item)}
                    </th>
                    <td className={cn(cell, 'text-muted-foreground')}>
                      <Sar halalas={item.before} />
                    </td>
                    <td className={cell}>
                      <Sar halalas={item.now} />
                    </td>
                  </tr>
                ))}
              </tbody>
              <tfoot>
                <tr className="border-t border-input font-semibold">
                  <th scope="row" className="py-1.5 text-start">
                    {t('editSalary.table.total')}
                  </th>
                  <td className={cell}>
                    <Sar halalas={change.monthly_wage_before} />
                  </td>
                  <td className={cell}>
                    <Sar halalas={change.monthly_wage_now} />
                  </td>
                </tr>
              </tfoot>
            </table>
            {state.status === 'ready'
              ? recordsOf(state.data, change).map((record) => (
                  <div key={`${record.changed_at}-${record.codes.join()}`} className="border-s-2 border-border ps-3">
                    <p className="font-semibold wrap-anywhere">{record.changed_by ? pick(record.changed_by.full_name_ar, record.changed_by.full_name_en) : t('trail.someone')}</p>
                    <p className="text-muted-foreground">{dates.instant(record.changed_at)}</p>
                    {/* Two people can have entered parts of it for the same day. */}
                    {record.codes.length < change.items.length ? (
                      <p className="text-muted-foreground">
                        {t('salaryChanges.entered', { names: change.items.filter(({ code }) => record.codes.includes(code)).map(nameOf).join(t('common.comma')) })}
                      </p>
                    ) : null}
                    {record.reason ? (
                      <p className="wrap-anywhere">
                        <bdi>{record.reason}</bdi>
                      </p>
                    ) : null}
                  </div>
                ))
              : null}
          </li>
        ))}
      </ol>
      {state.status === 'loading' ? <LoadingState lines={1} label={t('trail.loading')} /> : null}
      {state.status === 'failed' && state.failure.kind !== 'denied' ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t('trail.failed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={reload}>
            {t('trail.retry')}
          </Button>
        </InlineMessage>
      ) : null}
    </section>
  );
}
