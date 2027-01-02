import { useEffect, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../../paths';
import { payrollApi } from '../../payrollApi';
import { formatHours, formatSar } from '../../payrollModel';
import { Sar } from '../../payrollUi';
import { RiyalText } from '../../RiyalText';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { SalaryPreview } from './salaryApi';
import { type OwedMonth, owesNothing } from './pastModel';

// What closed months owe after a raise (T-0280 S7): every figure is the server's.

const linkClasses = 'font-medium text-primary underline underline-offset-4';

/** What belongs to a month and is in none of its amounts: hours paid by hand, and days that were settled outside payroll. */
function Beside({ outside_run: hand, days_settled_outside: days = [], saved = false }: Pick<OwedMonth, 'outside_run' | 'days_settled_outside'> & { saved?: boolean }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  return (
    <>
      {hand ? (
        <div data-by-hand="" className="rounded-card border border-dashed border-border px-3 py-2">
          <p className="flex flex-wrap items-baseline justify-between gap-x-3 font-medium">
            <span>{t(hand.difference < 0 ? 'editSalary.past.hand.less' : 'editSalary.past.hand.title')}</span>
            <Sar halalas={Math.abs(hand.difference)} unit />
          </p>
          <p className="mt-0.5 text-xs text-muted-foreground">
            {hand.minutes > 0 ? `${t('payslip.hours', { h: formatHours(hand.minutes) })} · ` : null}
            <RiyalText>{t('editSalary.past.hand.wasNow', { was: formatSar(hand.before), now: formatSar(hand.now) })}</RiyalText>
          </p>
          <p className="mt-1">{t(saved ? 'editSalary.past.hand.saved' : 'editSalary.past.hand.text')}</p>
        </div>
      ) : null}
      {days.length > 0 ? (
        <div data-settled-outside="">
          <InlineMessage>{t('editSalary.past.settledOutside', { days: days.map((day) => dates.civil(day)).join(t('common.comma')) })}</InlineMessage>
        </div>
      ) : null}
    </>
  );
}

function Month({ month: one, employeeId }: { month: SalaryPreview['months'][number]; employeeId: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const id = useId();
  const cell = 'py-1.5 ps-2 text-end rtl:text-start tabular-nums whitespace-nowrap';
  const { insurable_wage_before: was, insurable_wage_now: now } = one;
  return (
    <section aria-labelledby={id} data-month={one.month} className="flex flex-col gap-2 border-t border-border pt-3">
      <h4 id={id} className="flex flex-wrap items-baseline justify-between gap-x-3 font-semibold">
        <span>{monthLabel(one.month)}</span>
        <Sar halalas={one.difference} unit />
      </h4>
      {one.items.length > 0 ? (
        <table data-own-rows="" aria-labelledby={id} className="w-full">
          <thead className="text-xs text-muted-foreground">
            <tr>
              {(['item', 'was', 'now', 'difference'] as const).map((key) => (
                <th key={key} scope="col" className={key === 'item' ? 'py-1 text-start font-normal' : `${cell} font-normal`}>
                  {t(`editSalary.past.col.${key}`)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {one.items.map((item) => (
              <tr key={`${item.kind} ${item.code}`} className="border-t border-border">
                <th scope="row" className="py-1.5 text-start font-normal wrap-anywhere">
                  {pick(item.name_ar, item.name_en)}
                  {item.kind === 'DEDUCTION' ? <span className="block text-xs text-muted-foreground">{t('editSalary.past.deduction')}</span> : null}
                </th>
                <td className={`${cell} text-muted-foreground`}>
                  <Sar halalas={item.before} />
                </td>
                <td className={cell}>
                  <Sar halalas={item.now} />
                </td>
                <td className={`${cell} font-medium`}>
                  <Sar halalas={item.difference} signed />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p className="text-muted-foreground">{t('editSalary.past.nothingMoves')}</p>
      )}
      {one.raise_left_unpaid ? <InlineMessage>{t('editSalary.past.leftUnpaid')}</InlineMessage> : null}
      <Beside {...one} />
      {was !== null && now !== null && was !== now ? (
        <p data-insured="">
          <RiyalText>{t('editSalary.past.insured', { was: formatSar(was), now: formatSar(now) })}</RiyalText>
        </p>
      ) : null}
      {one.paid_differs ? (
        <InlineMessage tone="warning">
          {t('editSalary.past.paidDiffers')}{' '}
          <Link href={PAYROLL_PATHS.payslip(one.run_id, employeeId)} className={linkClasses}>
            {t('editSalary.past.openPayslip')}
          </Link>
        </InlineMessage>
      ) : null}
    </section>
  );
}

/** Closed months that nobody worked out: what is owed for them is paid outside the system, so they are named before and after saving. */
export function NotCalculated({ months }: { months: SalaryPreview['not_calculated'] }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (months.length === 0) return null;
  // Paid with a later run: what is missing is entered, and that is said with the month itself (q1097-5).
  const others = months.filter(({ reason }) => (reason as string) !== 'PAID_WITH_LATER_RUN');
  return (
    <InlineMessage tone="warning">
      <p className="font-semibold">{t('editSalary.past.notCalculated.title')}</p>
      <ul className="mt-1 flex flex-col gap-1">
        {months.map(({ month, reason }) => (
          <li key={month}>
            <span className="font-medium">{monthLabel(month)}:</span> {t(`editSalary.past.notCalculated.${reason}`, { defaultValue: '' })}
          </li>
        ))}
      </ul>
      {others.length > 0 ? <p className="mt-1">{t(others.length < months.length ? 'editSalary.past.notCalculated.byHandOthers' : 'editSalary.past.notCalculated.byHand')}</p> : null}
    </InlineMessage>
  );
}

/** Before it is saved: each closed month as it is and as it would be, and what the next run pays. */
export function PastMonths({ preview, employeeId, changed }: { preview: SalaryPreview; employeeId: string; /** Other figures than those shown before. */ changed: boolean }) {
  const { t } = usePayrollTranslation();
  const id = useId();
  return (
    <section aria-labelledby={id} data-past="" className="flex flex-col gap-3 rounded-card border border-border px-3.5 py-3 text-sm">
      {changed ? (
        <InlineMessage tone="warning" role="alert">
          {t('editSalary.past.changed')}
        </InlineMessage>
      ) : null}
      <div>
        <h3 id={id} className="flex flex-wrap items-baseline justify-between gap-x-3 font-semibold">
          <span>{t('editSalary.past.title')}</span>
          <Sar halalas={preview.total} unit />
        </h3>
        <p className="mt-0.5 text-muted-foreground">{t(owesNothing(preview) ? 'editSalary.past.nothing' : preview.total === 0 ? 'editSalary.past.noneInRun' : 'editSalary.past.text')}</p>
      </div>
      {preview.months.map((month) => (
        <Month key={month.run_id} month={month} employeeId={employeeId} />
      ))}
      {preview.months.some((one) => one.insurable_wage_before !== one.insurable_wage_now) ? <InlineMessage>{t('editSalary.past.insurance')}</InlineMessage> : null}
      <NotCalculated months={preview.not_calculated} />
    </section>
  );
}

/** After it: what every month owes now, and where it can be taken back. `found`: the answer was lost, so these are the figures shown before. */
export function SavedMonths({ months, employeeId, found }: { months: readonly OwedMonth[]; employeeId: string; found: boolean }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const id = useId();
  if (months.length === 0) return null;
  return (
    <section aria-labelledby={id} data-saved-months="" className="flex flex-col gap-3 text-sm">
      <div>
        <h3 id={id} className="font-semibold">
          {t('editSalary.past.savedTitle')}
        </h3>
        <p className="mt-0.5 text-muted-foreground">{t(found ? 'editSalary.past.savedFound' : 'editSalary.past.savedText')}</p>
      </div>
      <ul className="flex flex-col gap-3">
        {months.map((one) => (
          <li key={one.run_id} className="flex flex-col gap-2 border-t border-border pt-3">
            <p className="flex flex-wrap items-baseline justify-between gap-x-3 font-medium">
              <span>{monthLabel(one.month)}</span>
              <Sar halalas={one.difference} unit />
            </p>
            {one.difference === 0 ? <p className="text-muted-foreground">{t('editSalary.past.zero')}</p> : null}
            <Beside {...one} saved />
            <Link href={PAYROLL_PATHS.payslip(one.run_id, employeeId)} className={`${linkClasses} self-start`}>
              {t('editSalary.past.openCorrection', { month: monthLabel(one.month) })}
            </Link>
          </li>
        ))}
      </ul>
      <p className="text-muted-foreground">{t('editSalary.past.takeBack')}</p>
    </section>
  );
}

/** A lower salary in a closed month is refused: the payslip of each such month is corrected instead. Its run is looked up in his pay history. */
export function LoweredMonths({ months, employeeId }: { months: readonly string[]; employeeId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [runs, setRuns] = useState<ReadonlyMap<string, string>>(new Map());
  const years = [...new Set(months.map((month) => Number(month.slice(0, 4))))].join(' ');
  useEffect(() => {
    let left = false;
    void Promise.all(years.split(' ').map((year) => callApi(() => payrollApi.payHistory(client, employeeId, Number(year))))).then((answers) => {
      if (!left) setRuns(new Map(answers.flatMap((answer) => (answer.ok ? answer.data.months.flatMap((one) => (one.payslip && one.status === 'LOCKED' ? [[one.month, one.run_id] as const] : [])) : []))));
    });
    return () => void (left = true);
  }, [client, employeeId, years]);
  // The links come after the message was scrolled to: they have to be seen as well.
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    if (runs.size > 0) list.current?.scrollIntoView?.({ block: 'nearest' });
  }, [runs]);
  return (
    <ul ref={list} className="mt-1.5 flex flex-col gap-1 empty:hidden">
      {months.map((month) => {
        const run = runs.get(month);
        return run ? (
          <li key={month}>
            <Link href={PAYROLL_PATHS.correct(run, employeeId)} className={linkClasses}>
              {t('editSalary.refused.correct', { month: monthLabel(month) })}
            </Link>
          </li>
        ) : null;
      })}
    </ul>
  );
}
