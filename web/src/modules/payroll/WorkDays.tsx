import type { WorkDays } from './payrollTypes';
import { Sar } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

/** Something moved the days of this month: somebody reading the row should know. */
export function hasDayChanges(days: WorkDays): boolean {
  return days.unpaid.length > 0 || days.days_added > 0 || days.days_deducted > 0;
}

/**
 * Days added by hand stand apart: "31 + 1 of 31", because "32 of 31" reads like a mistake. Isolated left to right:
 * between Arabic words the two numbers would otherwise change places.
 */
export const paidDays = (days: WorkDays): string =>
  days.days_added > 0 ? `\u2066${days.days_paid - days.days_added} + ${days.days_added}\u2069` : String(days.days_paid);

/** Days paid, days not paid and why, and days entered by hand, each with what it moved (T-0198d). */
export function WorkDaysSection({ days }: { days: WorkDays }) {
  const { t } = usePayrollTranslation();
  const rows = [
    ...days.unpaid.map((item, index) => ({
      key: `${item.reason}-${index}`,
      label: t(`workDays.reason.${item.reason}`),
      // A sick day paid in part is not a day lost: say which part is missing.
      part: item.unpaid_bp < 10_000 ? t('workDays.part', { percent: item.unpaid_bp / 100 }) : null,
      days: item.days,
      amount: item.amount === null ? null : -item.amount,
    })),
    ...(days.days_added > 0
      ? [{ key: 'added', label: t('line.WORK_DAYS_ADDED'), part: null, days: days.days_added, amount: days.days_added_amount }]
      : []),
    ...(days.days_deducted > 0
      ? [{ key: 'deducted', label: t('line.WORK_DAYS_DEDUCTED'), part: null, days: days.days_deducted, amount: -days.days_deducted_amount }]
      : []),
  ];
  return (
    <section className="break-inside-avoid">
      <h2 className="mb-2 text-sm font-semibold">{t('workDays.title')}</h2>
      <p className="text-sm">{t('workDays.paid', { paid: paidDays(days), of: days.days_in_month })}</p>
      {rows.length > 0 ? (
        <table className="mt-2 w-full text-sm">
          <caption className="sr-only">{t('workDays.title')}</caption>
          <thead className="border-b border-border text-muted-foreground">
            <tr>
              <th scope="col" className="py-1.5 text-start font-medium">{t('workDays.why')}</th>
              <th scope="col" className="py-1.5 text-start font-medium">{t('workDays.days')}</th>
              <th scope="col" className="py-1.5 text-end font-medium">{t('workDays.amount')}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.key} className="border-b border-border">
                <th scope="row" className="py-1.5 text-start font-normal">
                  {row.label}{' '}
                  {row.part ? <span className="text-muted-foreground">({row.part})</span> : null}
                </th>
                <td className="py-1.5 tabular-nums">{row.days}</td>
                <td className="py-1.5 text-end">{row.amount === null ? t('workDays.unknown') : <Sar halalas={row.amount} signed />}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : null}
    </section>
  );
}
