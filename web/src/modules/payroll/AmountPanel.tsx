import { InfoIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { useMonthLabel } from '@/modules/time/timeUi';
import { type ItemGroups, itemSums, linesOf } from './amountParts';
import { CarriedForwardSection } from './CarriedForward';
import { Lines, Section } from './EmployeePayPanel';
import { payrollApi } from './payrollApi';
import { comparedCode, carriedOf, itemKey, linesOfKind } from './payrollModel';
import type { ComparisonItem, PayLine, PayrollRun, Payslip, RunComparison, RunEntry } from './payrollTypes';
import { Sar } from './payrollUi';
import { RiyalText } from './RiyalText';
import { Steps } from './run/SideDrawer';
import { usePayrollTranslation } from './usePayrollTranslation';
import { WorkDaysSection } from './WorkDays';

/** An amount of the table as the button that opens its parts. A zero stays a figure, unless `zero` says that it opens. */
export function AmountButton({ halalas, signed, about, quiet = false, info = false, zero = false, byArrows = false, onOpen }: { halalas: number; signed?: boolean; /** Column and person. */ about: string; /** Underlined only under the pointer or the keyboard: a table full of amounts. */ quiet?: boolean; /** With the sign that says there is more behind it. */ info?: boolean; /** Something stands behind a 0.00 too: a skipped installment. */ zero?: boolean; /** No stop of the Tab key: the arrow keys of the row lead to it. */ byArrows?: boolean; onOpen: () => void }) {
  if (halalas === 0 && !zero) return quiet ? <span className="font-normal text-muted-foreground"><Sar halalas={0} /></span> : <Sar halalas={0} />;
  return (
    <button
      type="button"
      data-amount
      tabIndex={byArrows ? -1 : undefined}
      aria-haspopup="dialog"
      className={cn(
        'cursor-pointer rounded-input underline-offset-4 outline-none focus-visible:ring-2 focus-visible:ring-ring max-md:min-h-11',
        info && 'inline-flex items-center gap-1.5',
        halalas === 0 && 'font-normal text-muted-foreground',
        quiet ? 'hover:underline focus-visible:underline' : 'underline decoration-dotted hover:decoration-solid',
      )}
      onClick={onOpen}
    >
      {info ? <InfoIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" /> : null}
      <Sar halalas={halalas} signed={signed} /> <span className="sr-only">({about})</span>
    </button>
  );
}

/** The frame of both panels: beside the table, and the focus goes back to the amount. */
function Frame({ title, description, steps, onClose, children }: { title: string; description: ReactNode; /** To the person before and after. */ steps?: ReactNode; onClose: () => void; children: (leaveFor: (next: () => void) => void) => ReactNode }) {
  const { t } = usePayrollTranslation();
  const [opener] = useState(() => document.activeElement);
  const next = useRef<(() => void) | null>(null);
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent
        closeLabel={t('panel.close')}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
          // The next panel opens from the amount too, so that its focus has a way back.
          next.current?.();
        }}
      >
        <div className="flex flex-col gap-1 border-b border-border px-4 py-4 sm:px-6">
          <DialogTitle>{title}</DialogTitle>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <DialogDescription>{description}</DialogDescription>
            {steps}
          </div>
        </div>
        <div className="flex min-h-0 grow flex-col gap-6 overflow-y-auto px-4 py-4 sm:px-6">
          {children((then) => {
            next.current = then;
            onClose();
          })}
        </div>
      </DrawerContent>
    </Dialog>
  );
}

function Net({ label, halalas }: { label: string; halalas: number }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 rounded-card bg-muted p-4">
      <span className="font-semibold">{label}</span>
      <span className="text-xl font-bold">
        <Sar halalas={halalas} unit />
      </span>
    </div>
  );
}

/** What one amount of one employee is made of (T-0201): the lines of his payslip, each with its days, hours, rate and source. */
export function AmountPanel({
  run,
  payslip,
  name,
  column,
  columnLabel,
  entries,
  pending,
  lineLabel,
  diff,
  comparison,
  groups,
  onPrevious,
  onNext,
  onWhole,
  onClose,
}: {
  /** The server's group of each item: the lines of the salary and of the additions. */
  groups?: ItemGroups;
  run: PayrollRun;
  payslip: Payslip;
  name: string;
  column: string;
  columnLabel: string;
  /** His entries that are in the numbers. */
  entries: readonly RunEntry[];
  /** Something was entered or changed after the calculation. */
  pending: boolean;
  lineLabel: (line: PayLine) => string;
  diff: ComparisonItem | undefined;
  comparison: RunComparison | null;
  /** The same column of the person before and after him in the table; null = at its end. */
  onPrevious: (() => void) | null;
  onNext: (() => void) | null;
  /** Opens everything about his pay. */
  onWhole: () => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const lines = linesOf(payslip.lines, column, groups);
  const parts = { entries, lineLabel, facts: payslip.facts };
  /** His net of the month before; without one there is nothing to compare with. */
  const wasPaid = diff?.previous_net;
  const changed = (diff?.changed_codes ?? []).map((code) => {
    const printed = comparison?.names?.find((one) => one.code === code);
    return lineLabel({ code, name_ar: printed?.name_ar, name_en: printed?.name_en } as PayLine);
  });
  return (
    <Frame
      title={t('amount.title', { column: columnLabel, name })}
      description={
        <>
          <bdi dir="ltr" className="font-mono">{payslip.employee_code}</bdi> · {t('panel.month', { month: monthLabel(run.month) })}
        </>
      }
      steps={<Steps onPrevious={onPrevious} onNext={onNext} />}
      onClose={onClose}
    >
      {(leaveFor) => (
        <>
          {pending ? <InlineMessage tone="warning">{t('amount.pending')}</InlineMessage> : null}
          {column === 'net' ? (
            <>
              <Net label={t('payslip.net')} halalas={payslip.net_amount} />
              <p className="text-sm text-muted-foreground">{t('amount.netIs')}</p>
              <Lines {...parts} title={t('payslip.earnings')} lines={linesOfKind(payslip.lines, 'EARNING')} total={payslip.gross_amount} />
              <Lines {...parts} title={t('payslip.deductions')} lines={linesOfKind(payslip.lines, 'DEDUCTION')} total={payslip.deduction_amount} />
            </>
          ) : column === 'diff' ? (
            <>
              <dl className="flex flex-col gap-2 text-sm">
                {[
                  { label: t('amount.now', { month: monthLabel(run.month) }), value: <Sar halalas={diff?.current_net ?? payslip.net_amount} /> },
                  { label: t('amount.before', { month: comparison ? monthLabel(comparison.previous_month) : '' }), value: typeof wasPaid === 'number' ? <Sar halalas={wasPaid} /> : diff ? t('diff.NOT_PREVIOUS') : '—' },
                ].map(({ label, value }) => (
                  <div key={label} className="flex justify-between gap-4 border-b border-border pb-2">
                    <dt>{label}</dt>
                    <dd>{value}</dd>
                  </div>
                ))}
                {typeof wasPaid === 'number' ? (
                  <div className="flex justify-between gap-4 font-semibold">
                    <dt>{columnLabel}</dt>
                    <dd><Sar halalas={diff?.net_difference ?? 0} signed unit /></dd>
                  </div>
                ) : null}
              </dl>
              {changed.length > 0 && typeof wasPaid === 'number' ? (
                <Section title={t('amount.changed')}>
                  <ChangedItems
                    // What was read of one person never stands under the name of the next.
                    key={payslip.employee_id}
                    items={changed.map((label, index) => ({ code: diff!.changed_codes[index]!, label }))}
                    payslip={payslip}
                    previousRun={comparison?.previous_run_id ?? null}
                  />
                </Section>
              ) : null}
            </>
          ) : (
            <Lines {...parts} title={columnLabel} lines={lines} total={lines.reduce((sum, line) => sum + line.amount, 0)} />
          )}
          {(column === 'basic' || column === 'EARNING:BASIC') && payslip.work_days ? <WorkDaysSection days={payslip.work_days} /> : null}
          {column === 'deductions' || column === 'deductionTotal' || column === 'net' ? <CarriedForwardSection lines={carriedOf(payslip)} /> : null}
          <div>
            <Button type="button" variant="outline" className="max-md:h-11" onClick={() => leaveFor(onWhole)}>
              {t('amount.whole')}
            </Button>
          </div>
        </>
      )}
    </Frame>
  );
}

/** What one item was and is, from the two payslips; a deduction below zero. Null = it is not in that payslip. */
function itemIn(payslip: Pick<Payslip, 'lines'>, code: string): number | null {
  const lines = payslip.lines.filter((line) => comparedCode(line) === code);
  return lines.length === 0 ? null : lines.reduce((sum, line) => sum + (line.kind === 'DEDUCTION' ? -line.amount : line.amount), 0);
}

/** Each item that moved the net since the month before, with both amounts (T-0230). */
function ChangedItems({ items, payslip, previousRun }: { items: readonly { code: string; label: string }[]; payslip: Payslip; previousRun: string | null }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [before, setBefore] = useState<Payslip | 'loading' | 'failed' | null>(previousRun ? 'loading' : null);
  useEffect(() => {
    if (!previousRun) return;
    let active = true;
    void callApi(() => payrollApi.getPayslip(client, previousRun, payslip.employee_id)).then((outcome) => active && setBefore(outcome.ok ? outcome.data : 'failed'));
    return () => {
      active = false;
    };
  }, [client, previousRun, payslip.employee_id]);
  const known = before !== null && typeof before === 'object' ? before : null;
  const amount = (halalas: number | null) => (halalas === null ? t('amount.noLine') : <Sar halalas={halalas} />);
  return (
    <>
      <ul className="list-disc ps-5 text-sm">
        {items.map(({ code, label }, index) => (
          <li key={`${code}-${index}`}>
            {label}
            {known ? (
              <span className="block text-muted-foreground">
                {t('amount.was')} {amount(itemIn(known, code))}
                {t('common.comma')}
                {t('amount.is')} {amount(itemIn(payslip, code))}
              </span>
            ) : null}
          </li>
        ))}
      </ul>
      {before === 'failed' ? <p role="status" className="text-sm text-muted-foreground">{t('amount.partsFailed')}</p> : null}
    </>
  );
}

/** What a total of the last row is made of: its items over the people shown, with how many have each. */
export function TotalPanel({
  run,
  payslips,
  column,
  columnLabel,
  lineLabel,
  groups,
  whole,
  onClose,
}: {
  run: PayrollRun;
  /** The people shown, or everybody. */
  payslips: readonly Payslip[];
  /** Everybody of the run, whoever the table shows now. */
  whole: boolean;
  /** The server's group of each item: the lines of the salary and of the additions. */
  groups?: ItemGroups;
  column: string;
  columnLabel: string;
  lineLabel: (line: PayLine) => string;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const sums = (title: string, pick: (lines: readonly PayLine[]) => PayLine[]) => {
    const items = itemSums(payslips, pick);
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
            {items.map(({ line, people, amount }) => (
              <tr key={itemKey(line)} className="border-b border-border">
                <th scope="row" className="py-2 text-start font-normal wrap-anywhere">
                  {lineLabel(line)} <span className="block text-xs text-muted-foreground">{t('amount.people', { count: people })}</span>
                </th>
                <td className="py-2 text-end align-top"><Sar halalas={amount} /></td>
              </tr>
            ))}
          </tbody>
          <tfoot className="font-semibold">
            <tr>
              <th scope="row" className="py-2 text-start">{t('payslip.total')}</th>
              <td className="py-2 text-end"><Sar halalas={items.reduce((sum, item) => sum + item.amount, 0)} unit /></td>
            </tr>
          </tfoot>
        </table>
      </Section>
    );
  };
  return (
    <Frame
      title={whole ? t('amount.title', { column: columnLabel, name: t('runPage.foot.run') }) : t('amount.totalTitle', { column: columnLabel })}
      description={`${t('amount.people', { count: payslips.length })} · ${t('panel.month', { month: monthLabel(run.month) })}`}
      onClose={onClose}
    >
      {() =>
        column === 'net' ? (
          <>
            <Net label={t('payslip.net')} halalas={payslips.reduce((sum, payslip) => sum + payslip.net_amount, 0)} />
            <p className="text-sm text-muted-foreground">{t('amount.netIs')}</p>
            {sums(t('payslip.earnings'), (lines) => linesOfKind(lines, 'EARNING'))}
            {sums(t('payslip.deductions'), (lines) => linesOfKind(lines, 'DEDUCTION'))}
          </>
        ) : (
          sums(columnLabel, (lines) => linesOf(lines, column, groups))
        )
      }
    </Frame>
  );
}
