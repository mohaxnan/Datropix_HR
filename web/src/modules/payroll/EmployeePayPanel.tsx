import { Fragment, type ReactNode, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import { AttendanceFacts } from './AttendanceFacts';
import { CarriedForwardSection, DamageLineNote } from './CarriedForward';
import { EntryList, type EntryListProps } from './EntryList';
import { entriesOfLine, lineSource } from './lineSource';
import { OvertimeRow, byUsualHour } from './OvertimeExplanation';
import { LineFormulaRow, WarningDetail } from './formula/LineFormula';
import { PersonByHand } from './outsidePayments/outsidePaymentsUi';
import { OutsideRunSection } from './OutsideRun';
import { PAYROLL_PATHS } from './paths';
import { PaymentBlock } from './payments/PaymentBlock';
import { isOpenRun } from './entryMonth';
import { carriedOf, formatHours, linesOfKind, warningText } from './payrollModel';
import { ENTRY_KINDS, type EntryKind, type PayLine, type Payslip, type RunEntry } from './payrollTypes';
import { Sar } from './payrollUi';
import { AddEntryButton } from './RunTableEntries';
import type { UncalculatedChanges } from './runEntries';
import { RiyalText } from './RiyalText';
import { usePayrollTranslation } from './usePayrollTranslation';
import { WorkDaysSection } from './WorkDays';
import { PERMISSION } from '@/lib/permissions';
import { useRecordRights } from './groupRights';

/**
 * One employee of the run beside its table (T-0197): the net, every item with where it comes from, and
 * what was entered this month, to add to, correct or delete without leaving the table.
 */
export function EmployeePayPanel({
  employeeId,
  name,
  code,
  about,
  payslip,
  changes,
  lineLabel,
  onAdd,
  onClose,
  items,
  ...list
}: Omit<EntryListProps, 'entries' | 'onEmptied' | 'kinds'> & {
  employeeId: string;
  name: string;
  code: string;
  /** Job, department and how he is paid, as far as they are known. */
  about: string;
  /** Null before the first calculation. */
  payslip: Payslip | null;
  changes: UncalculatedChanges;
  lineLabel: (line: PayLine) => string;
  onAdd: ((kind: EntryKind) => void) | null;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const [opener] = useState(() => document.activeElement);
  const mayFile = useRecordRights().can(PERMISSION.employeeRead);
  const { run } = list;
  const pay = { ...list, items, employeeId, name, payslip, changes, onAdd };
  const link = 'text-sm text-primary underline-offset-4 hover:underline';

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent
        closeLabel={t('panel.close')}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <div className="flex flex-col gap-1 border-b border-border px-4 py-4 sm:px-6">
          <DialogTitle>{name}</DialogTitle>
          <DialogDescription>
            <bdi dir="ltr" className="font-mono">{code}</bdi> · {t('panel.month', { month: monthLabel(run.month) })}
          </DialogDescription>
          {about ? <p className="text-sm text-muted-foreground">{about}</p> : null}
          <p className="mt-1 flex flex-wrap gap-x-6 gap-y-2">
            {payslip ? (
              <Link href={PAYROLL_PATHS.payslip(run.id, employeeId)} className={link}>
                {t('panel.payslip')}
              </Link>
            ) : null}
            {mayFile ? (
              <Link href={PEOPLE_PATHS.employeePay(employeeId)} className={link}>
                {t('payslip.employeeFile')}
              </Link>
            ) : null}
          </p>
        </div>
        <div className="flex min-h-0 grow flex-col gap-6 overflow-y-auto px-4 py-4 outline-none sm:px-6">
          <PayNotice {...pay} />
          {payslip ? (
            <>
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-card bg-muted p-4">
                <span className="font-semibold">{t('payslip.net')}</span>
                <span className="text-xl font-bold">
                  <Sar halalas={payslip.net_amount} unit />
                </span>
              </div>
              <PayLines {...pay} payslip={payslip} lineLabel={lineLabel} />
              <OutsideRunSection facts={payslip.facts} heading="h2">{pay.run.status === 'LOCKED' ? <PersonByHand run={pay.run} employeeId={pay.employeeId} /> : null}</OutsideRunSection>
            </>
          ) : null}
          <PayDetails {...pay} />
          {payslip ? <PayWarnings payslip={payslip} open={isOpenRun(run)} /> : null}
        </div>
      </DrawerContent>
    </Dialog>
  );
}

/** What the parts of a person's pay are made from; `payslip` null = before the first calculation. */
type PersonPay = Omit<EntryListProps, 'entries' | 'onEmptied' | 'kinds'> & {
  employeeId: string;
  name: string;
  payslip: Payslip | null;
  changes: UncalculatedChanges;
  onAdd: ((kind: EntryKind) => void) | null;
};

/** The figures are not those of now: nothing calculated yet, or something changed since. */
export function PayNotice({ run, items, isNew, employeeId, payslip, changes }: Pick<PersonPay, 'run' | 'items' | 'isNew' | 'employeeId' | 'payslip' | 'changes'>) {
  const { t } = usePayrollTranslation();
  if (!payslip) return <InlineMessage tone="info">{t('panel.notCalculated')}</InlineMessage>;
  const pending = items.some((entry) => entry.employee_id === employeeId && isNew(entry)) || ENTRY_KINDS.some((kind) => changes.of(employeeId, kind));
  if (pending) return <InlineMessage tone="warning">{t('panel.pending')}</InlineMessage>;
  return run.needs_recalculation ? <InlineMessage tone="warning">{t('panel.runChanged')}</InlineMessage> : null;
}

/** Every item with its source, the earnings and then the deductions. */
export function PayLines({ items, isNew, employeeId, payslip, lineLabel }: Pick<PersonPay, 'items' | 'isNew' | 'employeeId'> & { payslip: Payslip; lineLabel: (line: PayLine) => string }) {
  const { t } = usePayrollTranslation();
  const entries = items.filter((entry) => entry.employee_id === employeeId && !isNew(entry));
  return (
    <>
      <Lines title={t('payslip.earnings')} lines={linesOfKind(payslip.lines, 'EARNING')} facts={payslip.facts} total={payslip.gross_amount} entries={entries} lineLabel={lineLabel} />
      <Lines title={t('payslip.deductions')} lines={linesOfKind(payslip.lines, 'DEDUCTION')} total={payslip.deduction_amount} entries={entries} lineLabel={lineLabel} />
    </>
  );
}

/** What stands beside the figures: how he is paid, what was entered (and the way to add), his days, attendance and what was carried. */
export function PayDetails({ employeeId, name, payslip, onAdd, items, ...list }: Omit<PersonPay, 'changes'>) {
  const { t } = usePayrollTranslation();
  const entered = useRef<HTMLDivElement>(null);
  const { run } = list;
  const mine = items.filter((entry) => entry.employee_id === employeeId);
  const fromSheet = payslip?.facts.attendance?.overtime_minutes ?? 0;
  return (
    <>
      {payslip && run.status === 'LOCKED' ? <PaymentBlock run={run} payslipId={payslip.id} /> : null}
      <div ref={entered} tabIndex={-1} className="outline-none">
        <Section title={t('panel.entered')}>
          {fromSheet > 0 ? <p className="mb-2 text-sm">{t('runAttendance.inPanel', { h: t('payslip.hours', { h: formatHours(fromSheet) }) })}</p> : null}
          {mine.length === 0 ? <p className="text-sm text-muted-foreground">{t('panel.nothingEntered')}</p> : null}
          {mine.some((entry) => entry.kind === 'OVERTIME') && byUsualHour(payslip) ? <p className="text-sm text-muted-foreground">{t('cell.overtimeRate')}</p> : null}
          <EntryList {...list} name={name} items={items} entries={mine} kinds onEmptied={() => entered.current?.focus()} />
          {onAdd ? (
            <div className="mt-2 flex flex-wrap gap-2">
              {ENTRY_KINDS.map((kind) => (
                <AddEntryButton key={kind} kind={kind} name={name} onAdd={onAdd} />
              ))}
            </div>
          ) : null}
        </Section>
      </div>
      {payslip?.work_days ? <WorkDaysSection days={payslip.work_days} /> : null}
      {payslip?.facts.attendance ? (
        <Section title={t('fact.title')}>
          <AttendanceFacts payslip={payslip} />
        </Section>
      ) : null}
      {payslip ? <CarriedForwardSection lines={carriedOf(payslip)} /> : null}
    </>
  );
}

export function PayWarnings({ payslip, open }: { payslip: Payslip; /** The run can still be changed. */ open: boolean }) {
  const { t } = usePayrollTranslation();
  if (payslip.warnings.length === 0) return null;
  return (
    <Section title={t('payslip.warnings')}>
      <ul className="list-disc ps-5 text-sm text-warning-fg">
        {payslip.warnings.map((warning) => (
          <li key={warning}>
            {warningText(t, payslip, warning, open)}
            <WarningDetail payslip={payslip} code={warning} />
          </li>
        ))}
      </ul>
    </Section>
  );
}

export function Section({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id}>
      <h2 id={id} className="mb-2 text-sm font-semibold">{title}</h2>
      {children}
    </section>
  );
}

/** The items of the payslip, each with its source and the note it was entered with. */
export function Lines({
  title,
  lines,
  facts,
  total,
  entries,
  lineLabel,
}: {
  title: string;
  lines: PayLine[];
  /** Those of the payslip: they say whether overtime came from the attendance sheet. */
  facts?: Payslip['facts'];
  total: number;
  entries: readonly RunEntry[];
  lineLabel: (line: PayLine) => string;
}) {
  const { t } = usePayrollTranslation();
  const quantity = (line: PayLine) =>
    line.quantity === null || line.unit === null
      ? null
      : line.unit === 'DAYS'
        ? t('payslip.days', { count: line.quantity })
        : t('payslip.hours', { h: formatHours(line.quantity) });
  /** Two lines of one code: the note belongs to the one with its amount. */
  const notesOf = (line: PayLine) => {
    const found = entriesOfLine(line, entries);
    const single = lines.filter((other) => other.code === line.code).length === 1;
    return [...new Set(found.filter((entry) => single || entry.amount === line.amount).flatMap((entry) => (entry.note ? [entry.note] : [])))];
  };
  return (
    <Section title={title}>
      <table className="w-full text-sm">
        <caption className="sr-only">{title}</caption>
        <thead className="sr-only">
          <tr>
            <th scope="col">{t('payslip.item')}</th>
            <th scope="col"><RiyalText>{t('payslip.amount')}</RiyalText></th>
          </tr>
        </thead>
        <tbody>
          {lines.length === 0 ? (
            <tr>
              <td colSpan={2} className="py-1.5 text-muted-foreground">{t('payslip.none')}</td>
            </tr>
          ) : null}
          {lines.map((line, index) => (
            <Fragment key={`${line.code}-${index}`}>
              <tr className={line.overtime || line.formula ? undefined : 'border-b border-border'}>
                <th scope="row" className="py-2 text-start font-normal wrap-anywhere">
                  {lineLabel(line)}{' '}
                  <span className="block text-xs text-muted-foreground">
                    {[t(`panel.source.${lineSource(line, entries, facts)}`), quantity(line), line.rate_bp === null ? null : t('payslip.rate', { rate: (line.rate_bp / 100).toFixed(2) })]
                      .filter(Boolean)
                      .join(' · ')}
                  </span>{' '}
                  <DamageLineNote code={line.code} />
                  {notesOf(line).map((note) => (
                    <span key={note} className="block text-xs text-muted-foreground">
                      {t('col.note')}: {note}
                    </span>
                  ))}
                </th>
                <td className="py-2 text-end align-top">
                  <Sar halalas={line.amount} />
                </td>
              </tr>
              <OvertimeRow line={line} columns={2} />
              <LineFormulaRow line={line} columns={2} />
            </Fragment>
          ))}
        </tbody>
        <tfoot className="font-semibold">
          <tr>
            <th scope="row" className="py-2 text-start">{t('payslip.total')}</th>
            <td className="py-2 text-end">
              <Sar halalas={total} unit />
            </td>
          </tr>
        </tfoot>
      </table>
    </Section>
  );
}
