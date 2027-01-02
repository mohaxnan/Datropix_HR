import { useDateFormatters } from '@/lib/date';
import { formatSar } from '@/modules/payroll/payrollModel';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useLineLabel } from '@/modules/payroll/payrollUi';
import { useDuration, useMonthLabel } from '@/modules/time/timeUi';
import { entriesOf, isOutside } from '../adjust/adjustModel';
import type { Settlement } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { type SalaryMonth, inSentRun, linesOfMonth, notHere, salaryOf, standOf } from './salaryModel';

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

/**
 * What he signs: that he received everything only when the whole salary is here. Else he confirms what the settlement lists, and what is not in
 * its amount is named: months, all of the salary (calculated before it was part of this, or a pay group without any run), what is paid by hand,
 * overtime that is in no amount.
 */
export function Receipt({ settlement: s, name }: { settlement: Settlement; name: string }) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  const pick = usePick();
  const duration = useDuration();
  const list = (all: string[]) => all.join(t('months.and'));
  const missing = notHere(s).map((one) => t(`doc.ackMonth.${inSentRun(one) ? 'run' : standOf(one) === 'LEFT_OUT' ? 'leftOut' : 'not'}`, { month: month(one.month) }));
  const byHand = salaryOf(s).filter((one) => one.counts && one.outside_amount > 0).map((one) => t('doc.ackHandMonth', { month: month(one.month), amount: formatSar(one.outside_amount) }));
  // An addition that is paid by hand outside the settlement is listed in it, and not in what he received with it.
  const outside = entriesOf(s).filter(isOutside).map((entry) => t('doc.ackOutsideOne', { name: pick(entry.name_ar, entry.name_en ?? ''), amount: formatSar(entry.amount) }));
  const none = salaryOf(s).every(({ counts }) => !counts) && missing.length === 0;
  // Overtime recorded for him that no amount here pays (T-0326): he does not confirm that he received it.
  const unpaid = s.attendance_sheet?.overtime_unpaid_minutes ?? 0;
  const but = [
    ...(missing.length > 0 ? [t('doc.ackMonths', { months: list(missing) })] : []),
    ...(none ? [t('doc.ackNoSalary')] : []),
    ...(byHand.length > 0 ? [t('doc.ackByHand', { months: list(byHand) })] : []),
    ...(outside.length > 0 ? [t('doc.ackOutside', { items: list(outside) })] : []),
    ...(unpaid > 0 ? [t('doc.ackOvertime', { time: duration(unpaid) })] : []),
    // One of them may have been typed for it: what it pays is not known here.
    ...(unpaid > 0 && entriesOf(s).some((entry) => entry.kind === 'ADDITION') ? [t('doc.ackAdditions')] : []),
  ];
  return <p className="leading-relaxed">{but.length === 0 ? t('doc.ack', { name }) : [t('doc.ackListed', { name }), ...but].join(' ')}</p>;
}

/** And the months that are not in the net, or that are in it with nothing left. */
export function SalaryElsewhere({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  const nothingLeft = salaryOf(s).filter((one) => one.counts && one.amount === 0);
  return [...nothingLeft, ...notHere(s)].map((one) => (
    <div key={`${one.month}-${one.state}`} className="flex items-baseline justify-between gap-4 py-1.5">
      <dt className="text-muted-foreground">
        {t('salary.paper.month', { month: month(one.month) })}
        {one.counts ? <PaperMonth one={one} /> : null}
      </dt>
      <dd className="text-end">{one.counts ? <Money halalas={0} /> : t(inSentRun(one) ? 'salary.paper.run' : 'salary.paper.not')}</dd>
    </div>
  ));
}
