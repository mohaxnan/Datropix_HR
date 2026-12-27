import { CalculatorIcon, DownloadIcon, FileSpreadsheetIcon, FileUpIcon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { formatHours, formatSar } from './payrollModel';
import type { PayrollRun } from './payrollTypes';
import { type EntryFile, type EntryFileCheck, type EntryFileRow, MAX_ENTRY_ROWS, useEntryFile } from './useEntryFile';
import { usePayrollTranslation } from './usePayrollTranslation';
import { trialRefusalOf } from './trial/trialModel';

// The additions, deductions and overtime of many employees from one Excel file (T-0170): template →
// choose the file → what would happen to every row → save the ready ones → calculate.

/** What happened in the dialog when it closes. */
export interface EntryFileEnd {
  /** Items saved by it. */
  saved: number;
  /** A save got no answer, or the run closed meanwhile: the page reads the run and its items again. */
  reread: boolean;
}

/** Above the table of an open run, whichever of its tabs is shown. The dialog stays when the run closes meanwhile. */
export function EntryFileSection({
  run,
  editable,
  onClosed,
  onCalculate,
}: {
  run: PayrollRun;
  editable: boolean;
  onClosed: (end: EntryFileEnd) => void;
  onCalculate: () => void;
}) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      {editable ? (
        <section
          aria-label={t('excel.section')}
          className="mb-4 flex flex-wrap items-center justify-between gap-x-4 gap-y-3 rounded-card border border-border bg-card px-4 py-3 text-sm"
        >
          <p className="min-w-0 flex-1 basis-60">{t('excel.why')}</p>
          <Button type="button" variant="outline" className="max-md:h-11 max-sm:w-full" onClick={() => setOpen(true)}>
            <FileSpreadsheetIcon aria-hidden="true" />
            {t('excel.open')}
          </Button>
        </section>
      ) : null}
      {open ? (
        <EntryFileDialog
          run={run}
          onClose={(end) => {
            setOpen(false);
            onClosed(end);
          }}
          onCalculate={() => {
            setOpen(false);
            onCalculate();
          }}
        />
      ) : null}
    </>
  );
}

const BUSY_TEXT = { template: 'preparing', refused: 'preparing', check: 'checking', save: 'saving' } as const;

function EntryFileDialog({ run, onClose, onCalculate }: { run: PayrollRun; onClose: (end: EntryFileEnd) => void; onCalculate: () => void }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const state = useEntryFile(run);
  const { check, saved, busy, closed, unsure } = state;
  const [opener] = useState(() => document.activeElement);
  const resultRef = useRef<HTMLDivElement>(null);
  const draft = run.status === 'DRAFT';

  // The question is answered: the result is read out and is in view, also below a long list.
  useEffect(() => {
    if (check || saved) resultRef.current?.focus();
  }, [check, saved]);

  // Only a save must be waited for; a check or a download may be left.
  const saving = busy === 'save';
  const leave = () => (saving ? undefined : onClose({ saved: state.total, reread: state.doubt || closed }));
  const canSave = !closed && !saved && !!check?.check;

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : leave())}>
      <DialogContent
        closeLabel={t('common.close')}
        className="max-w-3xl max-sm:min-h-full"
        // Opened from state, not from a Radix trigger: the button that opened it gets the focus back here.
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <DialogTitle>{t('excel.title', { month: monthLabel(run.month) })}</DialogTitle>
        <DialogDescription>{saved ? t('excel.savedFrom', { file: state.file?.name }) : t('excel.about')}</DialogDescription>
        {closed ? (
          <InlineMessage tone="danger" role="alert">
            {t(saved ? 'excel.runClosedSaved' : unsure ? 'excel.runClosedUnsure' : 'excel.runClosed')}
          </InlineMessage>
        ) : check || saved ? (
          <div ref={resultRef} tabIndex={-1} className="flex flex-col gap-4 outline-none">
            {saved ? <SavedResult state={state} saved={saved} draft={draft} /> : <CheckResult state={state} check={check!} />}
          </div>
        ) : (
          <Steps state={state} />
        )}
        {/* Below a long list too, the answer to the last button is in view. */}
        <div className="sticky -bottom-6 -mx-6 -mb-6 mt-auto flex flex-col gap-3 border-t border-border bg-card px-6 py-3">
          {closed ? null : <Problem state={state} />}
          {/* Always mounted, so that a screen reader hears the progress. */}
          <p role="status" className="text-sm text-muted-foreground empty:hidden">
            {busy ? t(`excel.${BUSY_TEXT[busy]}`) : state.downloaded ? t(`excel.${state.downloaded}Done`) : null}
          </p>
          <DialogFooter>
            <Button type="button" variant="outline" className="max-sm:h-11" disabled={saving} onClick={leave}>
              {t(canSave && !unsure ? 'excel.closeUnsaved' : 'excel.close')}
            </Button>
            {canSave ? (
              <Button type="button" className="max-sm:h-11" disabled={!!busy} onClick={() => void state.save()}>
                {saving ? t('excel.saving') : t('excel.save', { count: check.ready })}
              </Button>
            ) : null}
            {saved && !closed ? (
              <Button type="button" className="max-sm:h-11" disabled={!!busy} onClick={onCalculate}>
                <CalculatorIcon aria-hidden="true" />
                {t(draft ? 'run.calculate' : 'run.recalculate')}
              </Button>
            ) : null}
          </DialogFooter>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function Steps({ state }: { state: EntryFile }) {
  const { t } = usePayrollTranslation();
  return (
    <ol className="flex flex-col gap-4">
      <Step n={1} title={t('excel.step1')} text={t('excel.step1Text')}>
        <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={() => void state.download('template')}>
          <DownloadIcon aria-hidden="true" />
          {t('excel.template')}
        </Button>
      </Step>
      <Step n={2} title={t('excel.step2')} text={t('excel.step2Text', { max: MAX_ENTRY_ROWS })}>
        <FilePicker state={state} label={t('excel.choose')} primary />
      </Step>
    </ol>
  );
}

function Step({ n, title, text, children }: { n: number; title: string; text: string; children: ReactNode }) {
  return (
    <li className="flex gap-3 rounded-card border border-border p-4">
      <span aria-hidden="true" className="flex size-7 shrink-0 items-center justify-center rounded-full bg-muted text-sm font-semibold tabular-nums">
        {n}
      </span>
      <div className="flex min-w-0 flex-col items-start gap-2">
        <p className="font-semibold">{title}</p>
        <p className="text-sm text-muted-foreground">{text}</p>
        {children}
      </div>
    </li>
  );
}

/** A native file input under a button that stays a real button for the keyboard. */
function FilePicker({ state, label, primary = false }: { state: EntryFile; label: string; primary?: boolean }) {
  const ref = useRef<HTMLInputElement>(null);
  return (
    <>
      <Button type="button" variant={primary ? 'default' : 'outline'} className="max-sm:h-11" disabled={!!state.busy} onClick={() => ref.current?.click()}>
        <FileUpIcon aria-hidden="true" />
        {label}
      </Button>
      <input
        ref={ref}
        type="file"
        hidden
        aria-label={label}
        accept=".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        onChange={(event) => {
          const picked = event.target.files?.[0];
          // The same file, corrected, can be chosen again.
          event.target.value = '';
          if (picked) void state.choose(picked);
        }}
      />
    </>
  );
}

/** Why the last step did not go through. */
function Problem({ state: { refusal, failure, unsure, file, check, busy, again } }: { state: EntryFile }) {
  const { t } = usePayrollTranslation();
  if (refusal) {
    const columns = refusal.columns.map((field) => t(`excel.column.${field}`, { defaultValue: field })).join(t('common.comma'));
    return (
      <InlineMessage tone="danger" role="alert">
        {t([`excel.file.${refusal.code}`, 'excel.file.NOT_XLSX'], { columns, max: MAX_ENTRY_ROWS })}
      </InlineMessage>
    );
  }
  if (failure) {
    return (
      <div className="flex flex-col items-start gap-2">
        {/* The commit into a trial run (T-0244 S9): it takes no entry. */}
        {trialRefusalOf(failure) === 'TRIAL_RUN' ? (
          <InlineMessage tone="danger" role="alert">
            {t('trial.noEntries')}
          </InlineMessage>
        ) : (
          <SaveFailureMessage failure={failure} denied={t('amountsRight.denied')} />
        )}
        {file && !check ? (
          <Button type="button" variant="outline" disabled={!!busy} onClick={() => void again()}>
            {t('excel.again')}
          </Button>
        ) : null}
      </div>
    );
  }
  return unsure && !busy ? (
    <InlineMessage tone="warning" role="alert">
      {t('excel.unsure')}
    </InlineMessage>
  ) : null;
}

// --- what the check found --------------------------------------------------------------------------

function CheckResult({ state, check }: { state: EntryFile; check: EntryFileCheck }) {
  const { t } = usePayrollTranslation();
  const of = (status: EntryFileRow['status']) => check.rows.filter((row) => row.status === status);
  const ready = of('READY');
  const minutes = check.ready_overtime_minutes ?? 0;
  const sums = [
    check.ready_additions > 0 ? t('excel.sumAdditions', { amount: formatSar(check.ready_additions) }) : null,
    check.ready_deductions > 0 ? t('excel.sumDeductions', { amount: formatSar(check.ready_deductions) }) : null,
    minutes > 0 ? t('excel.sumOvertime', { amount: formatHours(minutes) }) : null,
  ].filter(Boolean);
  const allSaved = check.ready === 0 && check.refused === 0 && check.already_saved > 0;
  return (
    <>
      <p className="text-sm">{t('excel.result', { file: state.file?.name })}</p>
      {state.changed ? (
        <InlineMessage tone="warning" role="alert">
          {t(`excel.${state.changed}`)}
        </InlineMessage>
      ) : null}
      {allSaved ? (
        <InlineMessage tone="success">{t('excel.allSaved')}</InlineMessage>
      ) : state.unsure ? null : (
        <InlineMessage tone="info">
          <p className="font-semibold">{t('excel.notSaved')}</p>
          <p>{t(check.ready > 0 ? 'excel.pressSave' : 'excel.nothingReady')}</p>
        </InlineMessage>
      )}
      {check.refused > 0 ? (
        <RowGroup title={t('excel.refused', { count: check.refused })} text={t('excel.refusedHint')} rows={of('REFUSED')}>
          <RefusedActions state={state} />
        </RowGroup>
      ) : null}
      {check.ready > 0 ? <RowGroup title={t('excel.ready', { count: check.ready })} text={sums.join(' · ')} rows={ready} /> : null}
      {check.already_saved > 0 ? (
        <RowGroup title={t('excel.already', { count: check.already_saved })} text={t('excel.savedHint')} rows={of('ALREADY_SAVED')} />
      ) : null}
      {check.refused === 0 ? (
        <div>
          <FilePicker state={state} label={t('excel.chooseOther')} />
        </div>
      ) : null}
    </>
  );
}

function RefusedActions({ state }: { state: EntryFile }) {
  const { t } = usePayrollTranslation();
  return (
    <div className="flex flex-wrap gap-2">
      <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={() => void state.download('refused')}>
        <DownloadIcon aria-hidden="true" />
        {t('excel.refusedDownload')}
      </Button>
      <FilePicker state={state} label={t('excel.chooseFixed')} />
    </div>
  );
}

/** Rows shown before "show all": the file may have a thousand. */
const FIRST_ROWS = 20;

function RowGroup({ title, text, rows, children }: { title: string; text: string; rows: readonly EntryFileRow[]; children?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const heading = useId();
  const [all, setAll] = useState(false);
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-2 text-sm">
      <h3 id={heading} className="text-base font-semibold">
        {title}
      </h3>
      {text ? <p className="text-muted-foreground">{text}</p> : null}
      {children}
      <ul className="divide-y divide-border rounded-card border border-border">
        {(all ? rows : rows.slice(0, FIRST_ROWS)).map((row) => (
          <FileRow key={row.row} row={row} />
        ))}
      </ul>
      {!all && rows.length > FIRST_ROWS ? (
        <div>
          <Button type="button" variant="outline" size="sm" className="max-sm:h-11" onClick={() => setAll(true)}>
            {t('excel.showAll', { n: rows.length })}
          </Button>
        </div>
      ) : null}
    </section>
  );
}

function FileRow({ row }: { row: EntryFileRow }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const person = row.employee_name_ar ? pick(row.employee_name_ar, row.employee_name_en ?? '') : null;
  const value =
    row.kind === 'OVERTIME'
      ? row.overtime_minutes !== null && `${formatHours(row.overtime_minutes)} ${t('cell.hours')}`
      : row.amount !== null && `${formatSar(row.amount)} ${t('common.sar')}`;
  const item = [row.kind ? t(`kind.${row.kind}`) : null, pick(row.name_ar, row.name_en ?? '')].filter(Boolean).join(' · ');
  return (
    <li className="flex flex-col gap-1 px-4 py-3">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4">
        <p>
          <span className="text-muted-foreground tabular-nums">{t('excel.row', { n: row.row })}</span>{' '}
          <span className="font-medium">
            {person ?? (row.employee_code ? t('excel.unknownCode', { code: row.employee_code }) : t('excel.noCode'))}
          </span>{' '}
          {person ? <bdi dir="ltr" className="font-mono text-xs text-muted-foreground">{row.employee_code}</bdi> : null}
        </p>
        {value ? <p className="font-semibold whitespace-nowrap tabular-nums">{value}</p> : null}
      </div>
      {item ? <p>{item}</p> : null}
      {row.new_name ? <p className="text-info-fg">{t('excel.newName')}</p> : null}
      {row.note ? <p className="break-words text-muted-foreground">{row.note}</p> : null}
      {row.same_name_in_run ? <p className="text-warning-fg">{t('excel.sameName')}</p> : null}
      {row.problems.map(({ field, code }) => (
        <p key={field} className="text-danger-fg">
          {t([`excel.problem.${field}.${code}`, `excel.problem.${field}.other`, 'excel.problem.row.other'])}
        </p>
      ))}
    </li>
  );
}

// --- after the save --------------------------------------------------------------------------------

function SavedResult({ state, saved, draft }: { state: EntryFile; saved: NonNullable<EntryFile['saved']>; draft: boolean }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      <InlineMessage tone="success">
        <p className="font-semibold">{saved.saved > 0 ? t('excel.saved', { count: saved.saved }) : t('excel.alreadyIn')}</p>
        <p>{t(draft ? 'excel.nextDraft' : 'excel.nextStale')}</p>
      </InlineMessage>
      {saved.refused > 0 ? (
        <section aria-label={t('excel.left', { count: saved.refused })} className="flex flex-col gap-2 text-sm">
          <h3 className="text-base font-semibold">{t('excel.left', { count: saved.refused })}</h3>
          <p className="text-muted-foreground">{t('excel.nextRefused')}</p>
          <RefusedActions state={state} />
        </section>
      ) : (
        <div>
          <FilePicker state={state} label={t('excel.chooseOther')} />
        </div>
      )}
    </>
  );
}
