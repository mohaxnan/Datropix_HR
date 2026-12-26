import { CalendarRangeIcon, DownloadIcon, FileUpIcon, UploadIcon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { MAX_ROSTER_ROWS, draftedRange, problemKeys, rejectedRows } from './rosterImportModel';
import type { RosterImportResult, RosterImportRow } from './scheduleTypes';
import { type RosterImport, useRosterImport } from './useRosterImport';
import { useScheduleTranslation } from './useScheduleTranslation';

// The roster from one Excel file (T-0262 S2): template → choose the file → upload → what was drafted and
// what was rejected. Nothing is published here: the rows become drafts, reviewed and published from the
// roster's own publish dialog.

/** What the dialog did, when it closes. */
export interface RosterImportEnd {
  /** Drafts were (or may have been) written: the roster is read again with its drafts shown. */
  reread: boolean;
  /** The first day the file drafted, when the reader asked to go to the drafts. */
  goTo: string | null;
}

const BUSY_TEXT = { template: 'preparing', rejected: 'preparing', upload: 'uploading' } as const;

export function RosterImportDialog({ canPublish, onClose }: { canPublish: boolean; onClose: (end: RosterImportEnd) => void }) {
  const { t } = useScheduleTranslation();
  const state = useRosterImport();
  const { result, busy } = state;
  const [opener] = useState(() => document.activeElement);
  const resultRef = useRef<HTMLDivElement>(null);

  // The answer is read out and in view, also below a long list.
  useEffect(() => {
    if (result) resultRef.current?.focus();
  }, [result]);

  // Only an upload must be waited for; a download may be left.
  const uploading = busy === 'upload';
  const range = result ? draftedRange(result) : null;
  const leave = (goTo: string | null = null) => (uploading ? undefined : onClose({ reread: state.touched, goTo }));

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : leave())}>
      <DialogContent
        closeLabel={t('common.close')}
        className="max-w-3xl max-sm:min-h-full"
        // Opened from a menu item: the page's menu button gets the focus back.
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <DialogTitle>{t('rosterImport.title')}</DialogTitle>
        <DialogDescription>{t('rosterImport.about')}</DialogDescription>
        {result ? (
          <div ref={resultRef} tabIndex={-1} className="flex flex-col gap-4 outline-none">
            <ImportResult state={state} result={result} canPublish={canPublish} />
          </div>
        ) : (
          <Steps state={state} />
        )}
        {/* Below a long list too, the answer to the last button is in view. */}
        <div className="sticky -bottom-6 -mx-6 -mb-6 mt-auto flex flex-col gap-3 border-t border-border bg-card px-6 py-3">
          <Problem state={state} />
          {/* Always mounted, so that a screen reader hears the progress. */}
          <p role="status" className="text-sm text-muted-foreground empty:hidden">
            {busy ? t(`rosterImport.${BUSY_TEXT[busy]}`) : state.downloaded ? t(`rosterImport.${state.downloaded}Done`) : null}
          </p>
          <DialogFooter>
            <Button type="button" variant="outline" className="max-sm:h-11" disabled={uploading} onClick={() => leave()}>
              {t('common.close')}
            </Button>
            {result && range ? (
              <Button type="button" className="max-sm:h-11" disabled={!!busy} onClick={() => leave(range.from)}>
                <CalendarRangeIcon aria-hidden="true" />
                {t('rosterImport.goToDrafts')}
              </Button>
            ) : null}
            {!result && state.file ? (
              <Button type="button" className="max-sm:h-11" disabled={!!busy} onClick={() => void state.upload()}>
                <UploadIcon aria-hidden="true" />
                {uploading ? t('rosterImport.uploading') : t('rosterImport.upload')}
              </Button>
            ) : null}
          </DialogFooter>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function Steps({ state }: { state: RosterImport }) {
  const { t } = useScheduleTranslation();
  return (
    <ol className="flex flex-col gap-4">
      <Step n={1} title={t('rosterImport.step1')} text={t('rosterImport.step1Text')}>
        <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={() => void state.download('template')}>
          <DownloadIcon aria-hidden="true" />
          {t('rosterImport.template')}
        </Button>
      </Step>
      <Step n={2} title={t('rosterImport.step2')} text={t('rosterImport.step2Text', { max: MAX_ROSTER_ROWS })}>
        <p className="text-sm font-medium">{t('rosterImport.pastRejected')}</p>
        <FilePicker state={state} label={t(state.file ? 'rosterImport.chooseOther' : 'rosterImport.choose')} primary={!state.file} />
        {state.file ? (
          <p className="text-sm">
            {t('rosterImport.chosen')} <bdi className="font-medium break-all">{state.file.name}</bdi>
          </p>
        ) : null}
      </Step>
      <Step n={3} title={t('rosterImport.step3')} text={t('rosterImport.step3Text')} />
    </ol>
  );
}

function Step({ n, title, text, children }: { n: number; title: string; text: string; children?: ReactNode }) {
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

/** A native file input under a button that stays a real button for the keyboard (same as the payroll entry file). */
function FilePicker({ state, label, primary = false }: { state: RosterImport; label: string; primary?: boolean }) {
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

/** Why the last step did not go through: one sentence per refusal of the file, 403, or no answer. */
function Problem({ state: { refusal, failure, unsure, file, busy, upload } }: { state: RosterImport }) {
  const { t } = useScheduleTranslation();
  if (refusal) {
    const columns = refusal.columns.map((field) => t(`rosterImport.column.${field}`, { defaultValue: field })).join(t('common.list'));
    return (
      <InlineMessage tone="danger" role="alert">
        {t(`rosterImport.file.${refusal.code}`, { columns, max: MAX_ROSTER_ROWS })}
      </InlineMessage>
    );
  }
  if (unsure) {
    return (
      <div className="flex flex-col items-start gap-2">
        <InlineMessage tone="warning" role="alert">
          {t('rosterImport.unsure')}
        </InlineMessage>
        {file ? (
          <Button type="button" variant="outline" disabled={!!busy} onClick={() => void upload()}>
            {t('rosterImport.again')}
          </Button>
        ) : null}
      </div>
    );
  }
  if (failure?.kind === 'denied') {
    return (
      <InlineMessage tone="danger" role="alert">
        {t('rosterImport.denied')}
      </InlineMessage>
    );
  }
  return failure ? <SaveFailureMessage failure={failure} /> : null;
}

// --- what the file did -----------------------------------------------------------------------------

function ImportResult({ state, result, canPublish }: { state: RosterImport; result: RosterImportResult; canPublish: boolean }) {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  const range = draftedRange(result);
  const rejected = rejectedRows(result);
  return (
    <>
      <p className="text-sm">
        {t('rosterImport.resultOf')} <bdi className="font-medium break-all">{state.file?.name}</bdi>
      </p>
      {result.drafted > 0 ? (
        <InlineMessage tone="success">
          <p className="font-semibold">{t('rosterImport.drafted', { count: result.drafted })}</p>
          {range ? <p>{t('rosterImport.draftedRange', { range: t('common.range', { from: dates.civil(range.from), to: dates.civil(range.to) }) })}</p> : null}
          {result.replaced > 0 ? <p>{t('rosterImport.replaced', { count: result.replaced })}</p> : null}
        </InlineMessage>
      ) : (
        <InlineMessage tone="warning">{t('rosterImport.noneDrafted')}</InlineMessage>
      )}
      <InlineMessage tone="info">
        <p className="font-semibold">{t('rosterImport.notPublished')}</p>
        <p>{t(canPublish ? 'rosterImport.nextPublish' : 'rosterImport.nextAsk')}</p>
      </InlineMessage>
      {result.rejected > 0 ? <RejectedRows state={state} rows={rejected} count={result.rejected} /> : null}
      <div>
        <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={state.chooseAnother}>
          <FileUpIcon aria-hidden="true" />
          {t('rosterImport.another')}
        </Button>
      </div>
    </>
  );
}

/** Rows shown before "show all": the file may have a thousand. */
const FIRST_ROWS = 20;

function RejectedRows({ state, rows, count }: { state: RosterImport; rows: readonly RosterImportRow[]; count: number }) {
  const { t } = useScheduleTranslation();
  const heading = useId();
  const [all, setAll] = useState(false);
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-2 text-sm">
      <h3 id={heading} className="text-base font-semibold">
        {t('rosterImport.rejected', { count })}
      </h3>
      <p className="text-muted-foreground">{t('rosterImport.rejectedHint')}</p>
      <div>
        <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={() => void state.download('rejected')}>
          <DownloadIcon aria-hidden="true" />
          {t('rosterImport.rejectedDownload')}
        </Button>
      </div>
      <ul className="divide-y divide-border rounded-card border border-border">
        {(all ? rows : rows.slice(0, FIRST_ROWS)).map((row) => (
          <RejectedRow key={row.row} row={row} />
        ))}
      </ul>
      {!all && rows.length > FIRST_ROWS ? (
        <div>
          <Button type="button" variant="outline" size="sm" className="max-sm:h-11" onClick={() => setAll(true)}>
            {t('rosterImport.showAll', { n: rows.length })}
          </Button>
        </div>
      ) : null}
    </section>
  );
}

function RejectedRow({ row }: { row: RosterImportRow }) {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  return (
    <li className="flex flex-col gap-1 px-4 py-3">
      <p className="flex flex-wrap items-baseline gap-x-3">
        <span className="text-muted-foreground tabular-nums">{t('rosterImport.row', { n: row.row })}</span>
        <span className="font-medium">
          {row.employee_code ? (
            <>
              {t('rosterImport.code')} <bdi dir="ltr" className="font-mono">{row.employee_code}</bdi>
            </>
          ) : (
            t('rosterImport.noCode')
          )}
        </span>
        {row.date ? <span>{dates.civil(row.date)}</span> : null}
      </p>
      {row.problems.map((problem) => (
        <p key={`${problem.field}.${problem.code}`} className="text-danger-fg">
          {t(problemKeys(problem))}
        </p>
      ))}
    </li>
  );
}
