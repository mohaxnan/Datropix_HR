import { CheckIcon, TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { FIRST_ROWS, RowProblems } from '../EntryFileDialog';
import { payrollApi } from '../payrollApi';
import { isOpenRun } from '../entryMonth';
import type { PayrollRun, RunEntryFile } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { useRunDirectory } from './runDirectory';
import { SideDrawer } from './SideDrawer';

/** The last file of additions and deductions above the table, in both views, and what became of its rows (T-0280 S5). */
export function LastEntryFile({ run, file, onUpload }: { run: PayrollRun; file: RunEntryFile; /** Null = not for this reader, or not now: then the refused rows are not his either. */ onUpload: (() => void) | null }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  const uploads = useRef(false);
  // The next dialog opens when the drawer has given the focus back: that is where the focus returns to.
  useEffect(() => {
    if (open || !uploads.current) return undefined;
    const waiting = setTimeout(() => {
      uploads.current = false;
      onUpload?.();
    }, 0);
    return () => clearTimeout(waiting);
  }, [open, onUpload]);
  return (
    <section aria-label={t('lastFile.title')} className="mb-3 flex flex-wrap items-center gap-x-2.5 gap-y-1 rounded-card border border-border bg-muted px-4 py-1.5 text-sm">
      <span className="text-muted-foreground">{t('lastFile.title')}</span>
      <Badge tone="success" icon={CheckIcon}>
        {t('lastFile.accepted')} <span className="tabular-nums">{file.saved}</span>
      </Badge>
      <Badge tone={file.refused > 0 ? 'danger' : 'muted'} icon={TriangleAlertIcon}>
        {t('lastFile.refused')} <span className="tabular-nums">{file.refused}</span>
      </Badge>
      <Button type="button" variant="ghost" size="sm" className="ms-auto max-md:h-11" aria-haspopup="dialog" onClick={() => setOpen(true)}>
        {t('lastFile.details')}
      </Button>
      {open ? (
        <Details
          run={run}
          file={file}
          onUpload={
            onUpload
              ? () => {
                  uploads.current = true;
                  setOpen(false);
                }
              : null
          }
          onClose={() => setOpen(false)}
        />
      ) : null}
    </section>
  );
}

function Details({ run, file, onUpload, onClose }: Parameters<typeof LastEntryFile>[0] & { onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const by = file.by ? pick(file.by.full_name_ar ?? '', file.by.full_name_en ?? '') || file.by.employee_code : null;
  const facts: Array<[label: string, value: ReactNode]> = [
    [t('lastFile.accepted'), file.saved],
    [t('lastFile.refused'), file.refused],
    ...(file.already_saved > 0 ? [[t('lastFile.already'), file.already_saved] as [string, ReactNode]] : []),
    [t('lastFile.at'), dates.instant(file.at)],
    ...(by ? [[t('lastFile.by'), by] as [string, ReactNode]] : []),
  ];
  return (
    <SideDrawer
      title={t('lastFile.title')}
      onClose={onClose}
      action={
        onUpload ? (
          <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={onUpload}>
            {t(file.refused > 0 ? 'lastFile.uploadFixed' : 'lastFile.uploadOther')}
          </Button>
        ) : null
      }
    >
      <dl className="rounded-card border border-border px-3.5 text-sm">
        {facts.map(([label, value]) => (
          <div key={label} className="flex items-baseline justify-between gap-4 py-2.5">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="text-end font-medium tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
      {file.refused === 0 ? null : onUpload ? (
        <RefusedRows run={run} file={file} />
      ) : (
        <InlineMessage tone="info">{t(isOpenRun(run) ? 'lastFile.noRight' : 'lastFile.closed')}</InlineMessage>
      )}
    </SideDrawer>
  );
}

function RefusedRows({ run, file }: { run: PayrollRun; file: RunEntryFile }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => payrollApi.refusedRowsOfLastFile(client, run.id), [client, run.id, file.at]);
  const pick = usePick();
  const { list } = useRunDirectory();
  const [all, setAll] = useState(false);
  /** The number as typed may differ in its letters' case; null = nobody the reader sees has it. */
  const nameOfCode = (code: string) => {
    const person = list.find((one) => one.employee_code.toLowerCase() === code.toLowerCase());
    return person ? pick(person.full_name_ar, person.full_name_en) : null;
  };
  if (state.status === 'loading') return <LoadingState lines={4} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  const { at, items } = state.data;
  // Somebody saved another file, or sent the run, since the page was read.
  if (at !== file.at) return <InlineMessage tone="info">{t('lastFile.moved')}</InlineMessage>;
  // The server forgets them after 30 days, and when the run is sent.
  if (items.length === 0) return <InlineMessage tone="info">{t('lastFile.gone')}</InlineMessage>;
  return (
    <section aria-label={t('excel.refused', { count: items.length })} className="flex flex-col gap-2 text-sm">
      <h3 className="font-semibold">{t('excel.refused', { count: items.length })}</h3>
      <p className="text-muted-foreground">{t('lastFile.hint')}</p>
      <ul className="divide-y divide-border rounded-card border border-border">
        {(all ? items : items.slice(0, FIRST_ROWS)).map(({ row, employee_code: code, problems }) => {
          const name = code ? nameOfCode(code) : null;
          return (
            <li key={row} className="flex flex-col gap-1 px-3.5 py-3">
              <p>
                <span className="text-muted-foreground tabular-nums">{t('excel.row', { n: row })}</span>{' '}
                <span className="font-medium wrap-anywhere">{name ?? (code ? t('excel.unknownCode', { code }) : t('lastFile.noCode'))}</span>{' '}
                {name ? (
                  <bdi dir="ltr" className="text-xs text-muted-foreground">
                    {code}
                  </bdi>
                ) : null}
              </p>
              <RowProblems problems={problems} />
            </li>
          );
        })}
      </ul>
      {!all && items.length > FIRST_ROWS ? (
        <Button type="button" variant="outline" size="sm" className="w-fit max-md:h-11" onClick={() => setAll(true)}>
          {t('excel.showAll', { n: items.length })}
        </Button>
      ) : null}
    </section>
  );
}
