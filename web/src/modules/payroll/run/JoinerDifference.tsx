import { useId } from 'react';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { useMonthLabel } from '@/modules/time/timeUi';
import { formatSar } from '../payrollModel';
import type { Payslip, PayrollRun } from '../payrollTypes';
import { type NamedLine, Sar, quantityText } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { columnRule } from './columnRules';
import { joinerLines, joinerSteps } from './joinerModel';
import type { Fact } from './SideDrawer';

/** Figures keep their own direction inside an Arabic sentence. */
const ltr = (text: string) => `\u2066${text}\u2069`;

/** Since when he is here, how many days of the month that leaves unpaid, and the pay they are taken from. A fact the server does not send has no row. */
export function useJoinerFacts(payslip: Payslip, run: PayrollRun): Fact[] {
  const { t: pay } = usePayrollTranslation();
  const { t } = usePayrunTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const { employment } = payslip.facts;
  const [line] = joinerLines(payslip);
  const days = line ? quantityText(line, pay) : null;
  return [
    ...(employment ? [{ label: t('joiner.joined'), value: dates.civil(employment.first_day) }] : []),
    ...(days ? [{ label: t('joiner.days'), value: days }] : []),
    { label: t('joiner.month'), value: monthLabel(run.month) },
    ...(employment ? [{ label: t('joiner.monthly'), value: <Sar halalas={employment.monthly_wage} unit /> }] : []),
  ];
}

/** What the days before joining take off each item, and how that is worked out. Every amount is the server's. */
export function JoinerDifference({ payslip, run, lineLabel }: { payslip: Payslip; run: PayrollRun; lineLabel: (line: NamedLine) => string }) {
  const { t: pay } = usePayrollTranslation();
  const { t } = usePayrunTranslation();
  const ids = useId();
  const lines = joinerLines(payslip);
  const steps = joinerSteps(payslip, run);
  // The first sentence says what the column is; here only how it is worked out.
  const rules = steps ? [] : columnRule('EARNING:JOINER_DIFFERENCE_BASIC', run.day_rules).slice(1);
  const cell = 'py-1.5 ps-3 text-end rtl:text-start tabular-nums whitespace-nowrap';
  const sar = (halalas: number) => ltr(formatSar(halalas));

  return (
    <>
      <table data-own-rows="" aria-label={t('joiner.table')} className="w-full text-sm">
        <thead className="text-xs text-muted-foreground">
          <tr>
            <th scope="col" className="py-1.5 text-start font-normal">
              {t('joiner.item')}
            </th>
            <th scope="col" className={cn(cell, 'font-normal')}>
              {t('joiner.amount')}
            </th>
          </tr>
        </thead>
        <tbody>
          {lines.map((line, index) => (
            <tr key={index} className="border-t border-border">
              <th scope="row" className="py-1.5 text-start font-normal wrap-anywhere">
                {/* All of them are of the days before joining: here each is told by the item it is taken from. */}
                {lineLabel(line.of_code ? { code: line.of_code } : line)}
              </th>
              <td className={cell}>
                <Sar halalas={line.amount} />
              </td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr className="border-t border-input font-semibold">
            <th scope="row" className="py-1.5 text-start">
              {t('joiner.sum')}
            </th>
            <td className={cell}>
              <Sar halalas={lines.reduce((sum, { amount }) => sum + amount, 0)} />
            </td>
          </tr>
        </tfoot>
      </table>
      {steps || rules.length > 0 ? (
        <section aria-labelledby={`${ids}-how`} className="flex flex-col gap-2 rounded-card bg-muted px-3.5 py-3 text-sm">
          <h3 id={`${ids}-how`} className="font-semibold">
            {t('joiner.how')}
          </h3>
          {steps ? (
            <ol className="flex list-decimal flex-col gap-1.5 ps-5 text-muted-foreground tabular-nums">
              <li>{t('joiner.stepMonthly', { monthly: sar(steps.monthly) })}</li>
              <li>{t('joiner.stepDay', { count: steps.of })}</li>
              <li>{t('joiner.stepAmount', { monthly: sar(steps.monthly), of: steps.of, days: steps.days, amount: sar(-steps.amount) })}</li>
              {lines.length > 1 ? <li>{t('joiner.split')}</li> : null}
            </ol>
          ) : (
            rules.map((rule) => (
              <p key={rule} className="text-muted-foreground">
                {pay(`columnRule.${rule}`)}
              </p>
            ))
          )}
        </section>
      ) : null}
    </>
  );
}
