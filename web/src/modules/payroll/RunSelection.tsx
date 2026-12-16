import { Columns3Icon, PrinterIcon, XIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { payrollApi } from './payrollApi';
import { ENTRY_KINDS, type EntryKind, type PayrollRun } from './payrollTypes';
import { MAX_PAYSLIPS_A_FILE, ROW_FACTS, type RowFact, payslipParts, peopleAt, saveShownFacts } from './runSelectionModel';
import { AddEntryButton } from './RunTableEntries';
import { usePayrollTranslation } from './usePayrollTranslation';

// Choosing employees in the run's table (T-0197 part 2): the boxes, the bar, the payslips of a selection.

/** Employee id → name, in the order they were ticked. */
export type Chosen = ReadonlyMap<string, string>;

/** A box with a target big enough for a finger; `some` = part of the list is ticked. */
export function PickBox({
  label,
  checked,
  some = false,
  onChange,
}: {
  label: string;
  checked: boolean;
  some?: boolean;
  onChange: (on: boolean) => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = some && !checked;
  }, [some, checked]);
  return (
    <label className="-my-1 flex size-11 shrink-0 items-center justify-center md:size-8">
      <input
        ref={ref}
        type="checkbox"
        aria-label={label}
        className="size-4 accent-primary"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
    </label>
  );
}

/** "all" = the whole run; "chosen" = the ticked employees. Each shows its answer beside its own button. */
export type PrintScope = 'all' | 'chosen';
type PrintProblem = { text: string; names?: string } | { failure: ApiFailure };

/**
 * The payslips as one PDF. One file holds {@link MAX_PAYSLIPS_A_FILE} people; with more the user takes
 * the parts one by one, because the server makes one file of a company at a time.
 */
export function usePayslipPrint(run: PayrollRun) {
  const client = useApiClient();
  const language = usePdfLanguage();
  const { t } = usePayrollTranslation();
  const [scope, setScope] = useState<PrintScope>('all');
  const [busy, setBusy] = useState(false);
  const [parts, setParts] = useState<string[][]>([]);
  const [saved, setSaved] = useState<ReadonlySet<number>>(new Set());
  const [done, setDone] = useState<number | null>(null);
  const [problem, setProblem] = useState<PrintProblem | null>(null);

  function reset() {
    setParts([]);
    setSaved(new Set());
    setDone(null);
    setProblem(null);
  }

  /** `ids` null = the whole run. `nameOf` names who the server refused. */
  async function request(ids: string[] | null, count: number, part: number | null, nameOf: (id: string) => string) {
    setBusy(true);
    setDone(null);
    setProblem(null);
    const outcome = await callApi<unknown>(() =>
      payrollApi.payslipsPdf(client, run.id, { ...(ids ? { employee_ids: ids } : {}), language }),
    );
    setBusy(false);
    if (outcome.ok) {
      saveBlob(`payslips-${run.month}-${count}${part === null ? '' : `-part${part + 1}`}.pdf`, outcome.data as Blob);
      setDone(count);
      if (part !== null) setSaved((prev) => new Set(prev).add(part));
      return;
    }
    const { details } = outcome.failure;
    const has = (code: string) => details.some((detail) => detail.field === 'employee_ids' && detail.code === code);
    const outside = peopleAt(details, ids ?? []);
    if (has('BUSY')) setProblem({ text: 'print.busy' });
    else if (has('TOO_MANY')) setProblem({ text: 'print.tooMany' });
    else if (outside.length > 0) setProblem({ text: 'print.notInRun', names: outside.map(nameOf).join(t('common.comma')) });
    else if (details.some((detail) => detail.code === 'NOT_CALCULATED')) setProblem({ text: 'print.notCalculated' });
    else setProblem({ failure: outcome.failure });
  }

  return {
    busy,
    scope,
    parts,
    saved,
    done,
    problem,
    reset,
    /** `ids` in the order of the table (employee code), so that a part is a range of the list. */
    print(next: PrintScope, ids: string[], nameOf: (id: string) => string) {
      reset();
      setScope(next);
      if (ids.length > MAX_PAYSLIPS_A_FILE) return setParts(payslipParts(ids));
      void request(next === 'all' ? null : ids, ids.length, null, nameOf);
    },
    printPart: (part: number, nameOf: (id: string) => string) => void request(parts[part]!, parts[part]!.length, part, nameOf),
  };
}

export type PayslipPrint = ReturnType<typeof usePayslipPrint>;

/** What became of the last print, under the button that asked for it. */
export function PrintResult({
  print,
  scope,
  run,
  outdated,
  nameOf,
}: {
  print: PayslipPrint;
  scope: PrintScope;
  run: PayrollRun;
  /** Entries changed after the calculation: the payslips do not have them. */
  outdated: boolean;
  nameOf: (id: string) => string;
}) {
  const { t } = usePayrollTranslation();
  const mine = print.scope === scope;
  const { parts, problem, done } = print;
  const total = parts.reduce((sum, part) => sum + part.length, 0);
  return (
    <div>
      {mine && parts.length > 0 ? (
        <div className="mt-2 flex flex-col gap-2 text-sm">
          <p>{t('print.parts', { max: MAX_PAYSLIPS_A_FILE, total })}</p>
          <div className="flex flex-wrap gap-2">
            {parts.map((part, index) => (
              <Button
                key={part[0]}
                type="button"
                size="sm"
                variant="outline"
                className="max-md:h-11"
                disabled={print.busy}
                onClick={() => print.printPart(index, nameOf)}
              >
                <PrinterIcon aria-hidden="true" />
                {t('print.part', { from: index * MAX_PAYSLIPS_A_FILE + 1, to: index * MAX_PAYSLIPS_A_FILE + part.length })}
                {print.saved.has(index) ? <> {t('print.partDone')}</> : null}
              </Button>
            ))}
          </div>
        </div>
      ) : null}
      {/* Always mounted, so that a screen reader hears the progress. */}
      <div role="status" className="text-sm not-empty:mt-2">
        {mine && print.busy ? (
          <p>{t('print.preparing')}</p>
        ) : mine && done !== null ? (
          <InlineMessage tone="success">
            <p>{t('print.done', { count: done })}</p>
            {run.status === 'LOCKED' ? null : <p>{t('print.draft')}</p>}
            {outdated ? <p className="font-semibold">{t('print.outdated')}</p> : null}
          </InlineMessage>
        ) : null}
      </div>
      {mine && problem ? (
        'text' in problem ? (
          <InlineMessage tone={problem.text === 'print.busy' ? 'warning' : 'danger'} role="alert" className="mt-2">
            {t(problem.text, { names: problem.names, max: MAX_PAYSLIPS_A_FILE })}
          </InlineMessage>
        ) : (
          <div className="mt-2">
            <SaveFailureMessage failure={problem.failure} />
          </div>
        )
      ) : null}
    </div>
  );
}

/** What can be done for the ticked employees. Stays at the bottom of the window while somebody is ticked. */
export function SelectionBar({
  chosen,
  hidden,
  onClear,
  onAdd,
  printing,
  onPrint,
  children,
}: {
  chosen: Chosen;
  /** How many ticked employees the search or a filter hides now: the action is for them too. */
  hidden: number;
  onClear: () => void;
  onAdd: ((kind: EntryKind) => void) | null;
  printing?: boolean;
  onPrint?: () => void;
  children?: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  if (chosen.size === 0) return null;
  return (
    <div className="sticky bottom-0 z-20 mt-4 bg-background pt-2 pb-3">
      <section aria-label={t('pick.bar')} className="rounded-card border border-primary bg-card px-4 py-3 text-sm shadow-md">
        <div className="flex flex-wrap items-center gap-2">
          <p role="status" className="me-auto">
            <span className="font-semibold">{t('pick.count', { count: chosen.size })}</span>
            {hidden > 0 ? <span className="block text-xs text-warning-fg">{t('pick.hidden', { count: hidden })}</span> : null}
          </p>
          <Button type="button" variant="ghost" size="sm" className="max-md:h-11" onClick={onClear}>
            <XIcon aria-hidden="true" />
            {t('pick.clear')}
          </Button>
          <div className="flex flex-wrap items-center gap-2">
            {onAdd ? ENTRY_KINDS.map((kind) => <AddEntryButton key={kind} kind={kind} name={t('pick.bar')} onAdd={onAdd} />) : null}
            {onPrint ? (
              <Button type="button" size="sm" className="max-md:h-11" disabled={printing} onClick={onPrint}>
                <PrinterIcon aria-hidden="true" />
                {t('print.chosen')}
              </Button>
            ) : null}
          </div>
        </div>
        {children}
      </section>
    </div>
  );
}

/** Shows or hides the columns with facts of the employee; the choice stays in this browser. */
export function ColumnChooser({
  offered,
  shown,
  onChange,
}: {
  /** What this server sends. */
  offered: readonly RowFact[];
  shown: readonly RowFact[];
  onChange: (next: RowFact[]) => void;
}) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button type="button" variant="outline" className="max-md:h-11" aria-expanded={open} onClick={() => setOpen((prev) => !prev)}>
        <Columns3Icon aria-hidden="true" />
        {t('facts.choose')}
      </Button>
      {open ? (
        <fieldset className="flex basis-full flex-wrap gap-x-6 rounded-card border border-border bg-card px-4 py-2">
          <legend className="sr-only">{t('facts.choose')}</legend>
          {offered.map((fact) => (
            <CheckboxField
              key={fact}
              name={`column-${fact}`}
              label={t(`facts.${fact}`)}
              checked={shown.includes(fact)}
              onChange={(on) => {
                const next = ROW_FACTS.filter((one) => (one === fact ? on : shown.includes(one)));
                saveShownFacts(next);
                onChange(next);
              }}
            />
          ))}
        </fieldset>
      ) : null}
    </>
  );
}
