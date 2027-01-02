import { EllipsisVerticalIcon, XIcon } from 'lucide-react';
import { useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { currentLocale } from '@/app/i18n';
import { useTranslation } from 'react-i18next';
import { readUnits } from '@/lib/numbers';
import { cn } from '@/lib/utils';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import type { Loan } from '@/modules/loans/loanTypes';
import { useClosedMonths } from './closedMonths';
import { useLoansTranslation } from '@/modules/loans/useLoansTranslation';
import { useMonthLabel } from '@/modules/time/timeUi';
import { formatSar, sarInputValue } from '../../payrollModel';
import type { PayrollRun } from '../../payrollTypes';
import { Sar } from '../../payrollUi';
import { RiyalText } from '../../RiyalText';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { type LoanChange, type OpenRow, type Plan, type SkippedRow, type Staged, applyAll, planOf, sumOf } from './loanPlan';

/** A change before the page gives it an id. */
export type NewChange = { kind: 'skip'; month: string; row: string } | { kind: 'undo'; month: string; skipId: string } | { kind: 'amount'; month: string; row: string; amount: number };

/** The codes of the plan as the loans module says them; another name where the server's field tells them apart. */
const SAID: Readonly<Record<string, string>> = { NOT_OPEN: 'MONTH_NOT_OPEN', NOTHING_CHANGED: 'SAME_AMOUNT', OUT_OF_RANGE: 'AMOUNT_RANGE' };

export function useRefusalText() {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  return (code: Extract<Staged, { ok: false }>['code']): string => (code === 'BUILT_ON' ? t('runLoans.builtOn') : tLoans(`refused.${SAID[code] ?? code}`));
}

/** One change in words. */
export function useChangeText() {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  return (change: LoanChange): string =>
    t(`runLoans.change.${change.kind}`, { month: monthLabel(change.month), amount: change.kind === 'amount' ? formatSar(change.amount) : '' });
}

type Row =
  | { kind: 'closed'; month: string; amount: number; state: string }
  | { kind: 'open'; month: string; amount: number; open: OpenRow; was: number | null; added: boolean }
  | { kind: 'skipped'; month: string; amount: 0; skip: SkippedRow; fresh: boolean };

/**
 * The whole schedule across the years: what was deducted, the skipped months with 0.00, what is still waiting. With unsaved
 * changes it is the schedule as it would be, and every month they touch says so. The sum is always the amount of the loan.
 */
export function LoanSchedule({
  loan,
  run,
  holder = () => null,
  plan,
  changes,
  editable,
  reason,
  reasonError,
  onReason,
  refused,
  onChange,
  onTry,
  onRemove,
  onClear,
}: {
  loan: Loan;
  /** null = in the employee's file, where no run stands before the reader. */
  run: PayrollRun | null;
  /** In the file: what became of the run that holds an installment; null = this reader cannot know. */
  holder?: (runId: string) => 'open' | 'sent' | null;
  /** With the unsaved changes. */
  plan: Plan;
  changes: readonly LoanChange[];
  editable: boolean;
  reason: string;
  reasonError: string | undefined;
  onReason: (reason: string) => void;
  /** Why the last choice was not taken over. */
  refused: string | null;
  onChange: (change: NewChange) => void;
  /** What the change would make of it, without taking it over. */
  onTry: (change: NewChange) => Staged;
  onRemove: (id: string) => void;
  onClear: () => void;
}) {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const monthName = useMonthName();
  const changeText = useChangeText();
  const heading = useId();
  const [asking, setAsking] = useState<OpenRow | null>(null);
  const stored = planOf(loan);
  /** What stands there now: this very installment, else the one of the same month. */
  const before = (row: OpenRow) => stored.open.find((one) => one.key === row.key && one.month === row.month) ?? stored.open.find((one) => one.month === row.month);
  /** Months before the run whose own payroll is closed: the server changes nothing in them. */
  const closedMonths = useClosedMonths(run, run && editable ? stored.open.filter((row) => row.month < run.month && row.runId === run.id).map((row) => row.month) : []);
  const closed = loan.installments.filter((item) => item.status === 'DEDUCTED' || item.status === 'SETTLED' || item.status === 'FORGIVEN');
  const isNew = (id: string) => changes.some((change) => change.id === id);
  const rows: Row[] = [
    ...closed.map((item): Row => ({ kind: 'closed', month: item.due_month, amount: item.amount, state: item.state })),
    ...plan.open.map((open): Row => {
      const was = before(open)?.amount;
      return { kind: 'open', month: open.month, amount: open.amount, open, was: was === undefined || was === open.amount ? null : was, added: was === undefined };
    }),
    ...plan.skipped.map((skip): Row => ({ kind: 'skipped', month: skip.month, amount: 0, skip, fresh: isNew(skip.id) })),
  ].sort((a, b) => a.month.localeCompare(b.month));
  const last = plan.open.at(-1);
  /** This month and the coming ones, and what this very run takes too; never what another run holds. */
  const mayChange = (row: OpenRow) => {
    const held = stored.open.find((one) => one.key === row.key)?.runId ?? null;
    if (!editable) return false;
    // In the file every month that no sent run holds: of a month whose payroll is closed the server says so.
    if (!run) return held === null || holder(held) !== 'sent';
    if (held !== null && held !== run.id) return false;
    return row.month >= run.month || (held === run.id && closedMonths !== null && !closedMonths.includes(row.month));
  };
  const statusOf = (row: Row): { text: string; note: string | null; unsaved: boolean } => {
    if (row.kind === 'closed') return { text: t(`runLoans.state.${row.state === 'DEDUCTED' ? 'deducted' : row.state === 'SETTLED_EOS' ? 'settledEos' : row.state === 'FORGIVEN' ? 'forgiven' : 'settled'}`), note: null, unsaved: false };
    if (row.kind === 'skipped') return { text: t('runLoans.state.skipped'), note: row.fresh ? t('runLoans.note.unsaved') : null, unsaved: row.fresh };
    const { open, was, added } = row;
    const inRun = (id: string) => {
      if (!run) return tLoans(`inFile.held.${holder(id) ?? 'unknown'}`);
      if (id !== run.id) return t('runLoans.note.otherRun');
      return t(closedMonths?.includes(open.month) ? 'runLoans.note.monthClosed' : 'runLoans.note.inRun');
    };
    const note = added ? t('runLoans.note.added') : was !== null ? t('runLoans.note.was', { amount: formatSar(was) }) : open.runId !== null ? inRun(open.runId) : open.state === 'CARRIED' ? t('runLoans.note.carried') : open.skip !== null ? t('runLoans.note.forSkip') : null;
    return { text: t('runLoans.state.waiting'), note, unsaved: added || was !== null };
  };
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-4">
      <h3 id={heading} className="sr-only">
        {t('runLoans.tab.schedule')}
      </h3>
      <div className="overflow-hidden rounded-card border border-border">
        <table className="w-full text-sm" data-own-rows="">
          <caption className="sr-only">{t(changes.length > 0 ? 'runLoans.captionNew' : 'runLoans.caption')}</caption>
          <thead className="bg-muted">
            <tr>
              {(['amount', 'month', 'year', 'state'] as const).map((key) => (
                <th key={key} scope="col" className="px-2.5 py-3 text-start font-semibold">
                  {t(`runLoans.col.${key}`)}
                </th>
              ))}
              {editable ? (
                <th scope="col" className="w-12">
                  <span className="sr-only">{t('rowMenu.label')}</span>
                </th>
              ) : null}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, index) => {
              const { text, note, unsaved } = statusOf(row);
              const undo = row.kind === 'skipped' && editable && (row.fresh || row.skip.canUndo) ? row.skip : null;
              const open = row.kind === 'open' && mayChange(row.open) ? row.open : null;
              return (
                <tr key={`${row.month}-${index}`} data-month={row.month} data-state={row.kind} data-unsaved={unsaved || undefined} className={cn('h-12 border-t border-border', unsaved && 'bg-warning-bg text-warning-fg')}>
                  <td className="px-2.5 py-2 tabular-nums">
                    <Sar halalas={row.amount} />
                  </td>
                  <td className="px-2.5 py-2">{monthName(row.month)}</td>
                  <td className="px-2.5 py-2 tabular-nums">{row.month.slice(0, 4)}</td>
                  <td className="px-2.5 py-2">
                    {text}
                    {note ? <span className={cn('block text-xs', !unsaved && 'text-muted-foreground')}>{note}</span> : null}
                  </td>
                  {editable ? (
                    <td className="py-1.5 pe-2 text-end">
                      {undo ? (
                        <RowMenu month={monthLabel(row.month)} items={[{ label: t('runLoans.menu.undo'), onSelect: () => onChange({ kind: 'undo', month: undo.month, skipId: undo.id }) }]} />
                      ) : open ? (
                        <RowMenu
                          month={monthLabel(row.month)}
                          items={[
                            { label: t('runLoans.menu.skip'), onSelect: () => onChange({ kind: 'skip', month: open.month, row: open.key }) },
                            // Nothing comes after the last month to take the difference.
                            ...(open.key === last?.key ? [] : [{ label: t('runLoans.menu.amount'), onSelect: () => setAsking(open) }]),
                          ]}
                        />
                      ) : null}
                    </td>
                  ) : null}
                </tr>
              );
            })}
          </tbody>
          <tfoot>
            <tr className="border-t-2 border-border bg-muted font-semibold">
              <td className="px-2.5 py-3 tabular-nums">
                <Sar halalas={sumOf(rows)} />
              </td>
              <th scope="row" colSpan={editable ? 4 : 3} className="px-2.5 py-3 text-start">
                {t('runLoans.sum')}
              </th>
            </tr>
          </tfoot>
        </table>
      </div>
      <div role="status" className="empty:hidden">
        {refused ? <InlineMessage tone="warning">{refused}</InlineMessage> : null}
      </div>
      {changes.length > 0 ? (
        <section aria-label={t('runLoans.unsaved', { count: changes.length })} className="flex flex-col gap-3 rounded-card border border-warning-border px-4 py-3.5 text-sm">
          <p role="status" className="font-semibold">
            {t('runLoans.unsaved', { count: changes.length })}
          </p>
          <ul className="flex flex-col gap-1.5">
            {changes.map((change) => (
              <li key={change.id} className="flex items-center justify-between gap-2">
                <span>
                  <RiyalText>{changeText(change)}</RiyalText>
                </span>
                <Button type="button" variant="ghost" size="icon" className="size-8 shrink-0 max-md:size-11" aria-label={t('runLoans.remove', { change: changeText(change) })} disabled={!editable} onClick={() => onRemove(change.id)}>
                  <XIcon aria-hidden="true" />
                </Button>
              </li>
            ))}
          </ul>
          {last ? (
            <p className="text-muted-foreground">
              <RiyalText>{t('runLoans.after', { month: monthLabel(last.month), last: formatSar(last.amount), sum: formatSar(sumOf(rows)) })}</RiyalText>
            </p>
          ) : null}
          <Field label={t('runLoans.reason')} hint={t('runLoans.reasonHint')} error={reasonError}>
            {(control) => <Input {...control} value={reason} disabled={!editable} onChange={(event) => onReason(event.target.value)} />}
          </Field>
          <Button type="button" variant="outline" className="w-fit max-md:h-11" disabled={!editable} onClick={onClear}>
            {t('runLoans.clear')}
          </Button>
        </section>
      ) : null}
      {asking ? (
        <AmountDialog
          key={asking.key}
          row={asking}
          title={monthLabel(asking.month)}
          onTry={(halalas) => onTry({ kind: 'amount', month: asking.month, row: asking.key, amount: halalas })}
          after={(result) => {
            const now = result.ok ? applyAll(stored, result.changes) : null;
            const end = now?.ok ? now.plan.open.at(-1) : undefined;
            return end ? t('runLoans.amount.after', { month: monthLabel(end.month), amount: formatSar(end.amount) }) : null;
          }}
          onClose={() => setAsking(null)}
          onTake={(halalas) => {
            onChange({ kind: 'amount', month: asking.month, row: asking.key, amount: halalas });
            setAsking(null);
          }}
        />
      ) : null}
    </section>
  );
}

function useMonthName() {
  const { i18n } = useTranslation();
  const format = new Intl.DateTimeFormat(currentLocale(i18n) === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory', { month: 'long', timeZone: 'UTC' });
  return (month: string) => format.format(new Date(`${month}-01T00:00:00Z`));
}

function RowMenu({ month, items }: { month: string; items: ReadonlyArray<{ label: string; onSelect: () => void }> }) {
  const { t } = usePayrollTranslation();
  const trigger = useRef<HTMLButtonElement>(null);
  const chosen = useRef<(() => void) | null>(null);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button ref={trigger} type="button" variant="outline" size="icon" className="size-8 bg-card text-foreground max-md:size-11" aria-label={t('runLoans.menu.of', { month })}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        // As the menu of a row of the table: what was chosen happens once the menu is gone and its button has the focus again.
        onCloseAutoFocus={(event) => {
          const run = chosen.current;
          if (!run) return;
          chosen.current = null;
          event.preventDefault();
          trigger.current?.focus();
          run();
        }}
      >
        {items.map(({ label, onSelect }) => (
          <DropdownMenuItem key={label} onSelect={() => (chosen.current = onSelect)}>
            {label}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Another amount for one month. What it does to the last month is said while it is typed; it is saved with the other changes. */
function AmountDialog({ row, title, onTry, after, onTake, onClose }: { row: OpenRow; title: string; onTry: (halalas: number) => Staged; after: (result: Staged) => string | null; onTake: (halalas: number) => void; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const refusalText = useRefusalText();
  const [text, setText] = useState(sarInputValue(row.amount));
  const [asked, setAsked] = useState(false);
  const halalas = readUnits(text, { decimals: 2, digits: 8, money: true });
  const result = halalas === null || halalas === row.amount ? null : onTry(halalas);
  const error = !text.trim() ? t('form.required') : halalas === null ? tLoans('error.AMOUNT') : result && !result.ok ? refusalText(result.code) : undefined;
  return (
    <FormDialog
      title={t('runLoans.amount.title')}
      description={title}
      saving={false}
      failure={null}
      hasErrors={false}
      submitLabel={t('runLoans.amount.take')}
      onClose={onClose}
      onSubmit={() => {
        setAsked(true);
        if (error || halalas === null) return true;
        if (halalas === row.amount) onClose();
        else onTake(halalas);
        return false;
      }}
    >
      <Field label={t('runLoans.amount.label')} hint={t('entries.amountHint')} required error={asked ? error : undefined}>
        {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={text} onChange={(event) => setText(event.target.value)} />}
      </Field>
      <p role="status" className="-mt-2 text-sm text-muted-foreground empty:hidden">
        {result?.ok && halalas !== null ? <RiyalText>{`${t('runLoans.amount.now', { amount: formatSar(halalas) })} ${after(result) ?? ''}`}</RiyalText> : null}
      </p>
    </FormDialog>
  );
}
