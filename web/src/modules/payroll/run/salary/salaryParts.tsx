import { useId } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { formatSar } from '../../payrollModel';
import type { PayrollRun } from '../../payrollTypes';
import { Sar } from '../../payrollUi';
import { RiyalText, typed } from '../../RiyalText';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SavedMonths } from './PastMonths';
import { recordedOf } from './pastModel';
import type { LaterSalary, Salary, SalaryChange, SalaryPreview } from './salaryApi';
import { type EffectLine, type NewPart, type Part, type Terms, beforeTheDate, changedParts, effectsOf, effectsOfMonths, newTotal } from './salaryModel';

// What stands around the fields of "edit salary": before and after, what it does to the months, what is recorded for later.

const OWN_LINE = { basic_salary: 'line.BASIC', housing_allowance: 'line.HOUSING', other_allowances: 'line.OTHER' } as const;
const LATER_LINE = { BASIC_SALARY: 'line.BASIC', HOUSING_ALLOWANCE: 'line.HOUSING', OTHER_ALLOWANCES: 'line.OTHER' } as const;

export function usePartName() {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  return ({ key, allowance }: Pick<Part, 'key' | 'allowance'>): string =>
    allowance ? pick(allowance.name_ar, allowance.name_en) : t(OWN_LINE[key as keyof typeof OWN_LINE]);
}

/** Every part and the total, as it is and as it will be: the server's figures, and whole halalas of what is typed. */
export function BeforeAfter({ parts, was, on }: { parts: readonly NewPart[]; was: number; on: string }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const partName = usePartName();
  const heading = useId();
  const total = newTotal(parts);
  // Figures read left to right in Arabic too: their decimals stand under each other.
  const cell = 'py-1.5 ps-3 text-end rtl:text-start tabular-nums whitespace-nowrap';
  const nextOf = ({ next, amount, allowance }: NewPart) =>
    next === null ? '—' : allowance && next === 0 && amount > 0 ? t('editSalary.table.ends') : <Sar halalas={next} />;
  return (
    <section aria-labelledby={heading} className="rounded-card border border-border px-3.5 py-3 text-sm">
      <h3 id={heading} className="font-semibold">
        {t('editSalary.table.title')}
      </h3>
      <p className="mt-0.5 text-xs text-muted-foreground">{t('editSalary.table.hint', { date: dates.civil(on) })}</p>
      <table data-own-rows="" className="mt-2 w-full">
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
          {parts.map((part) => (
            <tr key={part.key} data-part={part.key} className={cn('border-t border-border', part.next !== part.amount && 'font-semibold')}>
              <th scope="row" className={cn('py-1.5 text-start wrap-anywhere', part.next !== part.amount ? 'font-semibold' : 'font-normal')}>
                {partName(part)}
              </th>
              <td className={cn(cell, 'font-normal text-muted-foreground')}>
                <Sar halalas={part.amount} />
              </td>
              <td className={cell}>{nextOf(part)}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr data-part="total" className="border-t border-input font-semibold">
            <th scope="row" className="py-1.5 text-start">
              {t('editSalary.table.total')}
            </th>
            <td className={cell}>
              <Sar halalas={was} />
            </td>
            <td className={cell}>{total === null ? '—' : <Sar halalas={total} />}</td>
          </tr>
        </tfoot>
      </table>
    </section>
  );
}

/** Of a change that starts in a closed month: its payslips stay, and what an open run pays is said without a first month. */
function afterPast(lines: readonly EffectLine[], parts: readonly NewPart[], month: string | null): EffectLine[] {
  const changed = changedParts(parts).map(({ key }) => key);
  if (changed.length === 0) return [...lines];
  if (month === null) return [{ key: 'past' }];
  return [{ key: 'past' }, ...lines.flatMap((line) => (line.key === 'before' ? [{ key: 'inRun', parts: changed }] : ['after', 'same', 'firstFor'].includes(line.key) || (line.key === 'someDays' && line.month !== month) ? [] : [line]))];
}

/** Which months the new amounts reach, by the rules of the server. `terms` undefined = still being read. */
export function Effects({ salary, parts, run, terms, past }: { /** It starts in a closed month: the first month paid with it is said with the differences. */ past: boolean; salary: Salary; parts: readonly NewPart[]; run: PayrollRun | null; terms: Terms | null | undefined }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const partName = usePartName();
  const all = terms === undefined ? [] : run ? effectsOf(salary, parts, run, terms) : effectsOfMonths(salary, parts, terms);
  const lines = past ? afterPast(all, parts, run?.month ?? null) : all;
  const split = run && beforeTheDate(salary, parts, run, terms);
  const ofRun = run ? monthLabel(run.month) : '';
  const nameOf = (key: string) => parts.filter((part) => part.key === key).map(partName).join('');
  return (
    <InlineMessage className="flex flex-col gap-1.5">
      <p className="font-semibold">{t('editSalary.effect.title')}</p>
      {terms === undefined ? (
        <p>{t('editSalary.effect.reading')}</p>
      ) : (
        lines.map(({ key, parts: keys = [], month, date }) => (
          <p key={`${key} ${keys.join(' ')}`} data-effect={key}>
            {t(`editSalary.effect.${key}`, {
              items: keys.map(nameOf).join(t('common.comma')),
              month: month ? monthLabel(month) : '',
              date: date ? dates.civil(date) : '',
              run: ofRun,
            })}
          </p>
        ))
      )}
      {split ? <p>{t(`editSalary.effect.${split}`, { run: ofRun, date: dates.civil(salary.on) })}</p> : null}
    </InlineMessage>
  );
}

/** What is recorded from a later date on and stays: it has to be agreed to, because the new pay ends there. */
export function LaterPay({ later, checked, error, onChange }: { later: readonly LaterSalary[]; checked: boolean; error: string | undefined; onChange: (on: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const id = useId();
  const nameOf = ({ part, name_ar, name_en }: LaterSalary['amounts'][number]) =>
    part === 'ALLOWANCE' ? (name_ar ? typed(pick(name_ar, name_en ?? name_ar)) : t('editSalary.later.allowance')) : t(LATER_LINE[part]);
  return (
    <InlineMessage tone="warning" className="flex flex-col gap-2">
      <p className="font-semibold">{t('editSalary.later.title')}</p>
      <ul className="flex flex-col gap-1.5">
        {later.map((item) => (
          <li key={`${item.effective_from} ${item.kind}`}>
            {t(`editSalary.later.kind.${item.kind}`, { date: dates.civil(item.effective_from) })}{' '}
            <RiyalText>
              {item.amounts
                .map((one) => `${nameOf(one)} ${one.amount === 0 && one.part === 'ALLOWANCE' ? t('editSalary.later.ends') : `${formatSar(one.amount)} ${t('common.sar')}`}`)
                .join(t('common.comma'))}
            </RiyalText>
          </li>
        ))}
      </ul>
      <p>{t(later.some(({ kind }) => kind === 'CONTRACT') ? 'editSalary.later.stayContract' : 'editSalary.later.stay')}</p>
      <label className="flex items-start gap-2 font-medium max-md:min-h-11 max-md:items-center">
        <input
          type="checkbox"
          className="mt-0.5 size-4 shrink-0 accent-primary"
          checked={checked}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? id : undefined}
          onChange={(event) => onChange(event.target.checked)}
        />
        {t('editSalary.later.keep')}
      </label>
      {error ? (
        <p id={id} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </InlineMessage>
  );
}

/** Saved, with more to know than one line: later dates that moved, and other runs to calculate. */
export function Saved({ change, now, shown, employeeId }: { change: SalaryChange | null; now: Salary; /** What was shown of the closed months before it was saved. */ shown: SalaryPreview | null; employeeId: string }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const months = (needs: boolean) => (change?.runs ?? []).filter((run) => run.needs_recalculation === needs).map((run) => monthLabel(run.month));
  const calculate = months(true);
  const drafts = months(false);
  const moved = change?.moved_later ?? [];
  return (
    <>
      <InlineMessage tone="success" role="status">
        <p>{t(change ? 'editSalary.saved.text' : 'editSalary.saved.found', { date: dates.civil(now.on) })}</p>
        <p className="mt-1 font-semibold">
          {t('editSalary.table.total')}: <Sar halalas={now.monthly_total} unit />
        </p>
      </InlineMessage>
      <SavedMonths months={change ? (change.differences ?? []) : shown ? recordedOf(shown) : []} employeeId={employeeId} found={!change} />
      {moved.length > 0 ? (
        <section className="text-sm" data-moved="">
          <h3 className="font-semibold">{t('editSalary.saved.moved')}</h3>
          <ul className="mt-1.5 flex flex-col gap-1.5">
            {moved.map((item) => (
              <li key={item.effective_from}>
                {t('editSalary.saved.from', { date: dates.civil(item.effective_from) })}{' '}
                <RiyalText>
                  {(Object.keys(OWN_LINE) as Array<keyof typeof OWN_LINE>).map((key) => `${t(OWN_LINE[key])} ${formatSar(item[key])} ${t('common.sar')}`).join(t('common.comma'))}
                </RiyalText>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {!change && now.later.length > 0 ? <p className="text-sm">{t('editSalary.saved.maybeMoved')}</p> : null}
      {calculate.length > 0 ? <InlineMessage tone="warning">{t('editSalary.saved.calculate', { months: calculate.join(t('common.comma')) })}</InlineMessage> : null}
      {drafts.length > 0 ? <p className="text-sm">{t('editSalary.saved.draft', { months: drafts.join(t('common.comma')) })}</p> : null}
      {change ? null : <InlineMessage tone="warning">{t('editSalary.saved.runsUnknown')}</InlineMessage>}
    </>
  );
}
