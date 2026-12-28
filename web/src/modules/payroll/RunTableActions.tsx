import { ChevronDownIcon, DownloadIcon, FileSpreadsheetIcon, PrinterIcon } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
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
 * The table as Excel and the payslips (T-0201), in one menu; every choice says for how many people it is, because the
 * table may show only a part of the run. `menu` belongs in the line of tools, `messages` between it and the table.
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
  partTotal,
  iconOnly,
  nameOf,
  onStale,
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
  children: (parts: { menu: ReactNode; messages: ReactNode }) => ReactNode;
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

  const working = busy || print.busy;
  const menu = (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="outline"
          className={iconOnly ? 'w-(--button-height) px-0 max-md:size-11' : 'max-md:h-11'}
          aria-label={iconOnly ? t('runPage.table.export') : undefined}
          title={iconOnly ? t('runPage.table.export') : undefined}
          aria-busy={working || undefined}
        >
          {iconOnly ? <DownloadIcon aria-hidden="true" /> : null}
          {iconOnly ? null : busy ? t('download.busy') : t('runPage.table.export')}
          {iconOnly ? null : <ChevronDownIcon aria-hidden="true" />}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {shown.length > 0 ? (
          <DropdownMenuItem disabled={busy} onSelect={() => void download()}>
            <FileSpreadsheetIcon aria-hidden="true" />
            {t(partial ? 'download.shown' : 'download.all', { n: shown.length })}
          </DropdownMenuItem>
        ) : null}
        {partial && shown.length > 0 ? (
          <DropdownMenuItem disabled={print.busy} onSelect={() => print.print('shown', [...shownByCode], nameOf)}>
            <PrinterIcon aria-hidden="true" />
            {t('print.shown', { n: shown.length })}
          </DropdownMenuItem>
        ) : null}
        <DropdownMenuItem disabled={print.busy || all.length === 0} onSelect={() => print.print('all', [...all], nameOf)}>
          <PrinterIcon aria-hidden="true" />
          {t('print.all', { n: all.length })}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
  const messages = (
    <div className="mb-3">
      {/* The tabs and the pages say how many there are; a part of the run is said in words too. */}
      <p className={partial ? 'text-sm text-muted-foreground' : 'sr-only'} role="status">
        <span>{t('table.count', { shown: shown.length, total: all.length })}</span>
        {partTotal && shown.length > 0 ? <span className="block">{t('view.partNote')}</span> : null}
      </p>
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
  return children({ menu, messages });
}
