import { CalculatorIcon, CircleCheckIcon, CircleXIcon, CloudUploadIcon, DownloadIcon, FileUpIcon } from 'lucide-react';
import { type ReactNode, type RefObject, useEffect, useId, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { takenLine } from './entryName';
import { formatHours } from './payrollModel';
import type { PayrollRun } from './payrollTypes';
import { OutsideMark } from './OutsideRun';
import { Sar } from './payrollUi';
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

const BUSY_TEXT = { template: 'preparing', refused: 'preparing', check: 'checking', save: 'saving' } as const;

/** Opened from the table's export menu. It stays when the run closes meanwhile. */
export function EntryFileDialog({ run, onClose, onCalculate }: { run: PayrollRun; onClose: (end: EntryFileEnd) => void; onCalculate: () => void }) {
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
        className={cn('max-sm:min-h-full', check || saved ? 'max-w-3xl' : 'max-w-2xl')}
        // A file dropped beside its place must not open in the browser instead of the page.
        onDragOver={(event) => event.preventDefault()}
        onDrop={(event) => event.preventDefault()}
        // Opened from state, not from a Radix trigger: the button that opened it gets the focus back here.
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <DialogTitle>{t('tools.upload.title', { month: monthLabel(run.month) })}</DialogTitle>
        <DialogDescription>{saved ? t('excel.savedFrom', { file: state.file?.name }) : check ? t('excel.about') : `${t('tools.upload.lead')} ${t('excel.about')}`}</DialogDescription>
        {closed ? (
          <InlineMessage tone="danger" role="alert">
            {t(saved ? 'excel.runClosedSaved' : unsure ? 'excel.runClosedUnsure' : 'excel.runClosed')}
          </InlineMessage>
        ) : check || saved ? (
          <div ref={resultRef} tabIndex={-1} className="flex flex-col gap-4 outline-none">
            {saved ? <SavedResult state={state} saved={saved} draft={draft} /> : <CheckResult state={state} check={check!} />}
          </div>
        ) : (
          <>
            {run.last_entry_file ? (
              <p className="flex justify-between gap-4 rounded-card border border-border bg-muted px-4 py-3 text-sm">
                {t('lastFile.acceptedLast')} <span className="font-semibold tabular-nums">{run.last_entry_file.saved}</span>
              </p>
            ) : null}
            <Start state={state} />
          </>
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

/** The template, and the place for the file: pressed to choose it, or the file is dropped there. */
function Start({ state }: { state: EntryFile }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      <section aria-label={t('tools.upload.template')} className="rounded-card border border-border bg-muted p-4 text-sm">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="font-semibold">{t('tools.upload.template')}</p>
            <p className="text-muted-foreground">{t('tools.upload.templateHint')}</p>
          </div>
          <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={() => void state.download('template')}>
            <DownloadIcon aria-hidden="true" />
            {t('excel.template')}
          </Button>
        </div>
        <details className="mt-2">
          <summary className={cn('w-fit cursor-pointer rounded-input font-medium max-sm:min-h-11', focusRingClasses)}>{t('tools.upload.how')}</summary>
          <p className="mt-1 text-muted-foreground">{t('excel.step1Text')}</p>
        </details>
      </section>
      <DropPlace state={state} />
    </>
  );
}

function DropPlace({ state }: { state: EntryFile }) {
  const { t } = usePayrollTranslation();
  const ref = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  return (
    <>
      <button
        type="button"
        disabled={!!state.busy}
        onClick={() => ref.current?.click()}
        onDragOver={(event) => {
          event.preventDefault();
          setOver(true);
        }}
        onDragLeave={() => setOver(false)}
        onDrop={(event) => {
          event.preventDefault();
          setOver(false);
          const [dropped, ...more] = event.dataTransfer.files;
          if (!dropped || state.busy) return;
          if (more.length > 0) state.refuseMany();
          else void state.choose(dropped);
        }}
        className={cn(
          'flex w-full cursor-pointer flex-col items-center justify-center gap-1.5 rounded-card border border-dashed border-input px-4 py-9 text-sm hover:bg-muted disabled:cursor-default disabled:opacity-50',
          over && 'border-foreground bg-muted',
          focusRingClasses,
        )}
      >
        <CloudUploadIcon className="size-5" aria-hidden="true" />
        <span className="font-medium">{t('tools.upload.drop')}</span>{' '}
        <span className="text-muted-foreground">{t('tools.upload.kind', { max: MAX_ENTRY_ROWS })}</span>
      </button>
      <FileInput ref={ref} state={state} label={t('excel.choose')} />
    </>
  );
}

function FileInput({ ref, state, label }: { ref: RefObject<HTMLInputElement | null>; state: EntryFile; label: string }) {
  return (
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
  );
}

/** A native file input under a button that stays a real button for the keyboard. */
function FilePicker({ state, label }: { state: EntryFile; label: string }) {
  const ref = useRef<HTMLInputElement>(null);
  return (
    <>
      <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={() => ref.current?.click()}>
        <FileUpIcon aria-hidden="true" />
        {label}
      </Button>
      <FileInput ref={ref} state={state} label={label} />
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
    ...(check.ready_additions > 0 ? [{ key: 'additions', label: t('excel.sumAdditions'), amount: check.ready_additions }] : []),
    ...(check.ready_outside_run ? [{ key: 'outside', label: t('excel.outside'), amount: check.ready_outside_run }] : []),
    ...(check.ready_deductions > 0 ? [{ key: 'deductions', label: t('excel.sumDeductions'), amount: check.ready_deductions }] : []),
  ].map(({ key, label, amount }) => (
    <span key={key}>
      {label}: <Sar halalas={amount} unit />
    </span>
  ));
  if (minutes > 0) sums.push(<span key="overtime">{t('excel.sumOvertime', { amount: formatHours(minutes) })}</span>);
  const allSaved = check.ready === 0 && check.refused === 0 && check.already_saved > 0;
  return (
    <>
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <p>{t('excel.result', { file: state.file?.name })}</p>
        <Badge tone="success" icon={CircleCheckIcon}>{t('tools.upload.accepted', { n: check.ready })}</Badge>
        <Badge tone={check.refused > 0 ? 'danger' : 'muted'} icon={CircleXIcon}>{t('tools.upload.refused', { n: check.refused })}</Badge>
      </div>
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
      {check.ready > 0 ? <RowGroup title={t('excel.ready', { count: check.ready })} text={sums.length > 0 ? sums.flatMap((sum, index) => (index > 0 ? [' · ', sum] : [sum])) : null} rows={ready} /> : null}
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
export const FIRST_ROWS = 20;

function RowGroup({ title, text, rows, children }: { title: string; text: ReactNode; rows: readonly EntryFileRow[]; children?: ReactNode }) {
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
      : row.amount !== null && <Sar halalas={row.amount} unit />;
  /** The system may take it as well; a row that is refused takes nothing. */
  const twice = row.status === 'REFUSED' ? null : takenLine(row.also_taken_by_system);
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
      {item ? <p>{item} <OutsideMark entry={row} /></p> : null}
      {row.new_name ? <p className="text-info-fg">{t('excel.newName')}</p> : null}
      {row.note ? <p className="break-words text-muted-foreground">{row.note}</p> : null}
      {twice ? <p className="text-warning-fg">{t(`names.twice.${twice}`)}</p> : null}
      {row.same_name_in_run ? <p className="text-warning-fg">{t('excel.sameName')}</p> : null}
      <RowProblems problems={row.problems} />
    </li>
  );
}

/** Why a row is refused, each reason on its line. */
export function RowProblems({ problems }: { problems: EntryFileRow['problems'] }) {
  const { t } = usePayrollTranslation();
  return problems.map(({ field, code }) => (
    <p key={field} className="text-danger-fg">
      {t([`excel.problem.${field}.${code}`, `excel.problem.${field}.other`, 'excel.problem.row.other'])}
    </p>
  ));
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
