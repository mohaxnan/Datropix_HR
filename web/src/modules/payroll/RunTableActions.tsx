import { FileSpreadsheetIcon, PrinterIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { fileColumns } from './amountParts';
import { payrollApi } from './payrollApi';
import type { PayrollRun } from './payrollTypes';
import { type PayslipPrint, PrintResult } from './RunSelection';
import type { ColumnId } from './tableView';
import { usePayrollTranslation } from './usePayrollTranslation';

type Answer = { done: number } | { stale: true } | { failure: ApiFailure };

/**
 * Above the table: how many it shows, the table as Excel, and the payslips (T-0201). Every button says for
 * how many people it is, because the table may show only a part of the run.
 */
export function RunTableActions({
  run,
  calculatedAt,
  shown,
  shownByCode,
  all,
  columns,
  print,
  outdated,
  nameOf,
  onStale,
}: {
  run: PayrollRun;
  /** The calculation the table on screen comes from. */
  calculatedAt: string;
  /** The people shown, in the order of the rows; the payslips are printed by employee number. */
  shown: readonly string[];
  shownByCode: readonly string[];
  all: readonly string[];
  columns: readonly ColumnId[];
  print: PayslipPrint;
  /** Entries changed after the calculation. */
  outdated: boolean;
  nameOf: (id: string) => string;
  /** The run was calculated again somewhere else: the page reads it. */
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const language = usePdfLanguage();
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const partial = shown.length < all.length;

  // Other people or columns on screen: what was said here was about another table.
  const table = [calculatedAt, ...shown, ...columns].join(' ');
  const people = shownByCode.join(' ');
  useEffect(() => setAnswer((prev) => (prev && 'stale' in prev ? prev : null)), [table]);
  useEffect(() => {
    if (print.scope === 'shown' && !print.busy) print.reset();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only when the people change
  }, [people]);

  async function download() {
    setBusy(true);
    setAnswer(null);
    const outcome = await callApi<unknown>(() =>
      payrollApi.runTable(client, run.id, { calculated_at: calculatedAt, employee_ids: [...shown], columns: fileColumns(columns), language }),
    );
    setBusy(false);
    if (outcome.ok) {
      saveBlob(`payroll-${run.month}-${shown.length}.xlsx`, outcome.data as Blob);
      return setAnswer({ done: shown.length });
    }
    if (outcome.failure.details.some(({ code }) => code === 'STALE' || code === 'NOT_IN_RUN')) {
      setAnswer({ stale: true });
      return onStale();
    }
    setAnswer({ failure: outcome.failure });
  }

  return (
    <div className="mb-2">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-muted-foreground" role="status">
          <span>{t('table.count', { shown: shown.length, total: all.length })}</span>
          {partial && shown.length > 0 ? <span className="block">{t('view.partNote')}</span> : null}
        </p>
        <div className="flex flex-wrap gap-2">
          {shown.length > 0 ? (
            <Button type="button" variant="outline" className="max-md:h-11" disabled={busy} onClick={() => void download()}>
              <FileSpreadsheetIcon aria-hidden="true" />
              {busy ? t('download.busy') : t(partial ? 'download.shown' : 'download.all', { n: shown.length })}
            </Button>
          ) : null}
          {partial && shown.length > 0 ? (
            <Button type="button" variant="outline" className="max-md:h-11" disabled={print.busy} onClick={() => print.print('shown', [...shownByCode], nameOf)}>
              <PrinterIcon aria-hidden="true" />
              {t('print.shown', { n: shown.length })}
            </Button>
          ) : null}
          <Button type="button" variant="outline" className="max-md:h-11" disabled={print.busy || all.length === 0} onClick={() => print.print('all', [...all], nameOf)}>
            <PrinterIcon aria-hidden="true" />
            {t('print.all', { n: all.length })}
          </Button>
        </div>
      </div>
      <div role="status" className="text-sm not-empty:mt-2">
        {answer && 'done' in answer ? (
          <InlineMessage tone="success">
            <p>{t('download.done', { count: answer.done })}</p>
            {outdated ? <p className="font-semibold">{t('download.outdated')}</p> : null}
          </InlineMessage>
        ) : answer && 'stale' in answer ? (
          <InlineMessage tone="warning">{t('download.stale')}</InlineMessage>
        ) : null}
      </div>
      {answer && 'failure' in answer ? <div className="mt-2"><SaveFailureMessage failure={answer.failure} /></div> : null}
      <PrintResult print={print} scope="shown" run={run} outdated={outdated} nameOf={nameOf} />
      <PrintResult print={print} scope="all" run={run} outdated={outdated} nameOf={nameOf} />
    </div>
  );
}
