import { useDateFormatters } from '@/lib/date';
import { useLineLabel } from '@/modules/payroll/payrollUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import type { Settlement } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { type SalaryMonth, linesOfMonth, notHere, salaryOf, standOf } from './salaryModel';

/** The lines of a month under the names of a payslip, as they were when it was calculated. */
export function useSalaryLines(one: SalaryMonth) {
  const labelOf = useLineLabel(one.component_names, { words: one.words });
  return linesOfMonth(one).map((line, index) => ({ key: `${line.code}-${index}`, name: labelOf(line), amount: line.kind === 'DEDUCTION' ? -line.amount : line.amount }));
}

/** On the paper he signs: the months whose salary is paid (`sign` 1) or whose deductions are taken (-1), each with its days and lines. */
export function SalaryPaper({ settlement: s, sign }: { settlement: Settlement; sign: 1 | -1 }) {
  return salaryOf(s)
    .filter((one) => one.counts && one.amount * sign > 0)
    .map((one) => <PaperMonth key={one.month} one={one} />);
}

function PaperMonth({ one }: { one: SalaryMonth }) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  const dates = useDateFormatters();
  const lines = useSalaryLines(one);
  return (
    <span className="block ps-4 text-xs">
      <span className="block font-medium">
        {month(one.month)}, {t('openAttendance.days', { from: dates.civil(one.from), to: dates.civil(one.to) })}
      </span>
      {lines.map(({ key, name, amount }) => (
        <span key={key} className="block">
          {name}: <Money halalas={amount} />
        </span>
      ))}
      {one.outside_amount > 0 ? (
        <span className="block">
          {t('salary.outside')} <Money halalas={one.outside_amount} unit />
        </span>
      ) : null}
    </span>
  );
}

/** And the months that are not in the net. */
export function SalaryElsewhere({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  return notHere(s).map((one) => (
    <div key={`${one.month}-${one.state}`} className="flex items-baseline justify-between gap-4 py-1.5">
      <dt className="text-muted-foreground">{t('salary.paper.month', { month: month(one.month) })}</dt>
      <dd className="text-end">{t(standOf(one) === 'RUN' ? 'salary.paper.run' : 'salary.paper.not')}</dd>
    </div>
  ));
}
