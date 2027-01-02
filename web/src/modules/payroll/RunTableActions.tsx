import { BanknoteIcon, ChevronDownIcon, DownloadIcon, FileSpreadsheetIcon, type LucideIcon, NotebookPenIcon, PrinterIcon, UploadIcon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { navigate } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { fileColumns, notInFile } from './amountParts';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import type { PayrollRun } from './payrollTypes';
import { useRunFiles } from './run/runFiles';
import { type PayslipPrint, PrintResult } from './RunSelection';
import type { ColumnId } from './tableView';
import { useEntryFile } from './useEntryFile';
import { usePayrollTranslation } from './usePayrollTranslation';

type Kind = 'xlsx' | 'pdf';
type Answer = { done: number; whole: boolean } | { notes: true } | { stale: true } | { refused: string } | { failure: ApiFailure };

/** The parts of the menu that open in place. */
type Part = 'table' | 'notes' | 'transfers';

/**
 * What goes into the run from a file and what comes out of it, in one menu (T-0201, T-0278 S4): additions and deductions
 * and their template, the table as Excel, the report, the data of the transfers, and the payslips. Every choice says for
 * how many people it is, because the table may show only a part of the run. `menu` belongs in the line of tools,
 * `messages` between it and the table.
 */
export function RunTableActions({
  run,
  calculatedAt,
  shown,
  shownByCode,
  all,
  columns,
  emptyColumns,
  labelOf,
  print,
  outdated,
  partTotal,
  iconOnly,
  nameOf,
  onStale,
  onUpload,
  onReport,
  onBankFile,
  hasNotes,
  children,
}: {
  run: PayrollRun;
  /** The calculation the table on screen comes from. */
  calculatedAt: string;
  /** The people shown, in the order of the rows; the payslips are printed by employee number. */
  shown: readonly string[];
  shownByCode: readonly string[];
  all: readonly string[];
  columns: readonly ColumnId[];
  /** The table also shows items without an amount in the run, which the file does not have. */
  emptyColumns: boolean;
  labelOf: (id: ColumnId) => string;
  print: PayslipPrint;
  /** Entries changed after the calculation. */
  outdated: boolean;
  /** The last row of the table adds up those shown only, not the whole run. */
  partTotal: boolean;
  /** The button as its sign alone (old view). */
  iconOnly: boolean;
  nameOf: (id: string) => string;
  /** The run was calculated again somewhere else: the page reads it. */
  onStale: () => void;
  /** Opens the upload of an Excel file with additions and deductions; null = nothing can be entered in this run. */
  onUpload: (() => void) | null;
  /** Opens the report, which who may export prints or saves as PDF; null = not for this reader. */
  onReport: (() => void) | null;
  onBankFile: () => void;
  /** The server keeps notes on the people of a run (T-0280 S5). */
  hasNotes: boolean;
  children: (parts: { menu: ReactNode; messages: ReactNode }) => ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const language = usePdfLanguage();
  const template = useEntryFile(run);
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [open, setOpen] = useState<Part | null>(null);
  const contents = useId();
  const partial = shown.length < all.length;
  const files = useRunFiles(run);

  // Other people or columns on screen: what was said here was about another table.
  const table = [calculatedAt, ...shown, ...columns].join(' ');
  const people = shownByCode.join(' ');
  useEffect(() => setAnswer((prev) => (prev && 'stale' in prev ? prev : null)), [table]);
  useEffect(() => {
    if (print.scope === 'shown' && !print.busy) print.reset();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only when the people change
  }, [people]);

  /** What the server says of a file it does not make, in our words; null = the usual ones. */
  const refusalOf = ({ details }: ApiFailure): string | null => {
    const has = (code: string) => details.some((one) => one.code === code);
    return has('TOO_MANY_TO_PRINT') ? t('tools.export.tooManyToPrint') : has('BUSY') ? t('tools.export.busy') : details.some(({ field, code }) => field === 'notes' && code === 'TOO_MANY') ? t('tools.export.tooManyNotes') : null;
  };
  const failed = (failure: ApiFailure) => {
    const why = refusalOf(failure);
    setAnswer(why ? { refused: why } : { failure });
  };

  /** Every note of the run, whoever the table shows. */
  async function downloadNotes(kind: Kind) {
    setBusy(true);
    setAnswer(null);
    const outcome = await callApi<unknown>(() => (kind === 'pdf' ? payrollApi.runNotesPdf : payrollApi.runNotesXlsx)(client, run.id, language));
    setBusy(false);
    if (!outcome.ok) return failed(outcome.failure);
    saveBlob(`payroll-notes-${run.month}.${kind}`, outcome.data as Blob);
    setAnswer({ notes: true });
  }

  async function download(whole: boolean, kind: Kind) {
    // Everybody is asked for in the order on screen when everybody is on it.
    const ids = whole && partial ? all : shown;
    setBusy(true);
    setAnswer(null);
    const outcome = await callApi<unknown>(() =>
      (kind === 'pdf' ? payrollApi.runTablePdf : payrollApi.runTable)(client, run.id, { calculated_at: calculatedAt, employee_ids: [...ids], columns: fileColumns(columns), language }),
    );
    setBusy(false);
    if (outcome.ok) {
      saveBlob(`payroll-${run.month}-${ids.length}.${kind}`, outcome.data as Blob);
      return setAnswer({ done: ids.length, whole });
    }
    if (outcome.failure.details.some(({ code }) => code === 'STALE' || code === 'NOT_IN_RUN')) {
      setAnswer({ stale: true });
      return onStale();
    }
    failed(outcome.failure);
  }

  const { closed } = template;
  // Refused, because the run was sent elsewhere: it is read again, and the upload goes with it (q974-8).
  useEffect(() => {
    if (closed) onStale();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, when it was refused
  }, [closed]);

  /** With a filter on, what is always of the whole run says so. */
  const ofWhole = (label: string) => (partial ? `${label} ${t('tools.export.ofWhole')}` : label);
  const working = busy || print.busy || template.busy !== null;
  const name = t(onUpload ? 'runPage.table.uploadExport' : 'runPage.table.export');
  const lacks = notInFile(columns).map(labelOf).join(t('common.comma'));
  /** A dialog opens once the menu has given the focus back: that is where the focus returns to later. */
  const next = useRef<(() => void) | null>(null);
  const afterMenu = (then: () => void) => () => {
    next.current = then;
  };
  const row = 'min-h-9 max-md:min-h-11';
  const inner = cn(row, 'ps-9');
  const partButton = (key: Part, Icon: LucideIcon, label: string) => (
    <DropdownMenuItem
      className={row}
      aria-expanded={open === key}
      onSelect={(event) => {
        event.preventDefault();
        setOpen(open === key ? null : key);
      }}
    >
      <Icon aria-hidden="true" />
      <span className="grow">{label}</span>
      <ChevronDownIcon className={cn(open === key && 'rotate-180')} aria-hidden="true" />
    </DropdownMenuItem>
  );
  const menu = (
    <DropdownMenu onOpenChange={() => setOpen(null)}>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="outline"
          className={iconOnly ? 'w-(--button-height) px-0 max-md:size-11' : 'max-md:h-11'}
          aria-label={iconOnly ? name : undefined}
          title={iconOnly ? name : undefined}
          aria-busy={working || undefined}
        >
          {iconOnly ? <DownloadIcon aria-hidden="true" /> : null}
          {iconOnly ? null : busy ? t('download.busy') : name}
          {iconOnly ? null : <ChevronDownIcon aria-hidden="true" />}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="max-h-(--radix-dropdown-menu-content-available-height) max-w-80 overflow-y-auto p-1.5"
        onCloseAutoFocus={() => {
          next.current?.();
          next.current = null;
        }}
      >
        {onUpload ? (
          <>
            <DropdownMenuItem className={row} onSelect={afterMenu(onUpload)}>
              <UploadIcon aria-hidden="true" />
              {t('runPage.table.upload')}
            </DropdownMenuItem>
            <DropdownMenuItem className={row} disabled={template.busy !== null} onSelect={() => void template.download('template')}>
              <DownloadIcon aria-hidden="true" />
              {ofWhole(t('tools.export.template'))}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
          </>
        ) : null}
        {partButton('table', FileSpreadsheetIcon, t('tools.export.table'))}
        {open === 'table' ? (
          <>
            {partial && shown.length > 0 ? (
              <DropdownMenuItem className={inner} disabled={busy} aria-describedby={contents} onSelect={() => void download(false, 'xlsx')}>
                {t('tools.export.excelShown', { n: shown.length })}
              </DropdownMenuItem>
            ) : null}
            <DropdownMenuItem className={inner} disabled={busy || all.length === 0} aria-describedby={contents} onSelect={() => void download(true, 'xlsx')}>
              {t('tools.export.excelAll', { n: all.length })}
            </DropdownMenuItem>
            {partial && shown.length > 0 ? (
              <DropdownMenuItem className={inner} disabled={busy} aria-describedby={contents} onSelect={() => void download(false, 'pdf')}>
                {t('tools.export.pdfShown', { n: shown.length })}
              </DropdownMenuItem>
            ) : null}
            <DropdownMenuItem className={inner} disabled={busy || all.length === 0} aria-describedby={contents} onSelect={() => void download(true, 'pdf')}>
              {t('tools.export.pdfAll', { n: all.length })}
            </DropdownMenuItem>
            <p id={contents} className="ps-9 pe-2 pb-1.5 text-xs text-muted-foreground">
              {t('tools.export.contents')}
              {emptyColumns ? ` ${t('tools.export.noEmpty')}` : null}
              {lacks ? ` ${t('tools.export.lacks', { names: lacks })}` : null}
            </p>
            {onReport ? (
              <DropdownMenuItem className={inner} onSelect={afterMenu(onReport)}>
                {ofWhole(t(files.summary ? 'tools.export.report' : 'runPage.report'))}
              </DropdownMenuItem>
            ) : null}
          </>
        ) : null}
        {hasNotes ? partButton('notes', NotebookPenIcon, t('tools.export.notes')) : null}
        {open === 'notes' ? (
          <>
            {(['xlsx', 'pdf'] as const).map((kind) => (
              <DropdownMenuItem key={kind} className={inner} disabled={busy} aria-describedby={contents} onSelect={() => void downloadNotes(kind)}>
                {ofWhole(t(`tools.export.notes_${kind}`))}
              </DropdownMenuItem>
            ))}
            <p id={contents} className="ps-9 pe-2 pb-1.5 text-xs text-muted-foreground">
              {t('tools.export.notesAbout')}
            </p>
          </>
        ) : null}
        {files.bankFile || files.handover ? partButton('transfers', BanknoteIcon, t('tools.export.transfers')) : null}
        {open === 'transfers' ? (
          <>
            {files.bankFile ? (
              <DropdownMenuItem className={inner} onSelect={afterMenu(onBankFile)}>
                {ofWhole(t('run.wps'))}
              </DropdownMenuItem>
            ) : null}
            {files.handover ? (
              <DropdownMenuItem className={inner} onSelect={() => navigate(PAYROLL_PATHS.handover(run.id))}>
                {ofWhole(t('hs.title'))}
              </DropdownMenuItem>
            ) : null}
          </>
        ) : null}
        <DropdownMenuSeparator />
        {partial && shown.length > 0 ? (
          <DropdownMenuItem className={row} disabled={print.busy} onSelect={() => print.print('shown', [...shownByCode], nameOf)}>
            <PrinterIcon aria-hidden="true" />
            {t('print.shown', { n: shown.length })}
          </DropdownMenuItem>
        ) : null}
        <DropdownMenuItem className={row} disabled={print.busy || all.length === 0} onSelect={() => print.print('all', [...all], nameOf)}>
          <PrinterIcon aria-hidden="true" />
          {t('print.all', { n: all.length })}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
  const messages = (
    <div>
      {/* The tabs, the pages and the last row show how many there are; a search or a filter is said to everybody. */}
      <p className={partTotal && shown.length > 0 ? 'mb-3 text-sm text-muted-foreground' : 'sr-only'} role="status">
        <span>{t('table.count', { shown: shown.length, total: all.length })}</span>
        {partTotal && shown.length > 0 ? <>{'. '}<span>{t('view.partNote')}</span></> : null}
      </p>
      <div role="status" className="text-sm not-empty:mb-3">
        {answer && 'done' in answer ? (
          <InlineMessage tone="success">
            <p>
              {t('download.done', { count: answer.done })} {partial ? t(answer.whole ? 'tools.export.doneWhole' : 'tools.export.doneShown') : null}
            </p>
            {lacks ? <p>{t('tools.export.lacks', { names: lacks })}</p> : null}
            {outdated ? <p className="font-semibold">{t('download.outdated')}</p> : null}
          </InlineMessage>
        ) : answer && 'notes' in answer ? (
          <InlineMessage tone="success">{t('tools.export.notesDone')}</InlineMessage>
        ) : answer && 'stale' in answer ? (
          <InlineMessage tone="warning">{t('download.stale')}</InlineMessage>
        ) : null}
        {template.busy ? <p className="text-muted-foreground">{t('excel.preparing')}</p> : template.downloaded ? <InlineMessage tone="success">{t('tools.export.templateDone')}</InlineMessage> : null}
      </div>
      {answer && 'refused' in answer ? (
        <InlineMessage tone="warning" role="alert" className="mb-3">
          {answer.refused}
        </InlineMessage>
      ) : null}
      {answer && 'failure' in answer ? <div className="mb-3"><SaveFailureMessage failure={answer.failure} /></div> : null}
      {template.closed ? (
        <InlineMessage tone="danger" role="alert" className="mb-3">
          {t('excel.runClosed')}
        </InlineMessage>
      ) : template.failure ? (
        <div className="mb-3">
          <SaveFailureMessage failure={template.failure} denied={t('amountsRight.denied')} />
        </div>
      ) : null}
      <PrintResult print={print} scope="shown" run={run} outdated={outdated} nameOf={nameOf} />
      <PrintResult print={print} scope="all" run={run} outdated={outdated} nameOf={nameOf} />
    </div>
  );
  return children({ menu, messages });
}
