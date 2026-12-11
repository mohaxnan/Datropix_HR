import { DownloadIcon, TableIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { LoadMore, Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { monthOf } from '@/modules/leave/leaveModel';
import { TIME_PATHS } from './paths';
import { SUMMARY_COLUMNS, formatDuration, summaryCsv } from './timeModel';
import { timeApi } from './timeApi';
import type { AttendanceSummary, AttendanceSummaryItem } from './timeTypes';
import { MonthNav, timeTdClasses, timeThClasses, useEmployeeDirectory, useMonthLabel } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** The export reads every page with the largest page size the API allows. */
export const EXPORT_PAGE = 200;

/** `/time/summary` — the month's totals per employee in my scope, and "Export CSV" for payroll / Excel. */
export function MonthlySummaryPage() {
  const { t } = useTimeTranslation();
  const today = useTodayCivilDate();
  const [month, setMonth] = useState(() => monthOf(today));
  return (
    <>
      <PageHeader title={t('summary.title')} subtitle={t('summary.subtitle')} />
      <MonthNav month={month} today={today} onChange={setMonth} />
      <SummaryTable key={month} month={month} />
    </>
  );
}

function SummaryTable({ month }: { month: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const directory = useEmployeeDirectory();
  const list = usePaged((cursor) => timeApi.summary(client, month, { cursor }), [client, month]);
  const [exporting, setExporting] = useState(false);
  const [exportFailure, setExportFailure] = useState<ApiFailure | null>(null);

  const employee = (id: string) => directory.byId.get(id);
  const nameOf = (id: string) => {
    const found = employee(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };

  async function exportCsv() {
    setExporting(true);
    setExportFailure(null);
    const items: AttendanceSummaryItem[] = [];
    let cursor: string | undefined;
    for (;;) {
      const outcome = await callApi(() => timeApi.summary(client, month, { cursor, limit: EXPORT_PAGE }));
      if (!outcome.ok) {
        setExporting(false);
        setExportFailure(outcome.failure);
        return;
      }
      items.push(...outcome.data.items);
      if (!outcome.data.page.has_more || !outcome.data.page.next_cursor) break;
      cursor = outcome.data.page.next_cursor;
    }
    const header = [t('summary.csv.code'), t('summary.csv.name'), ...SUMMARY_COLUMNS.map((column) => t(`summary.col.${column}`))];
    const rows = items.map((item) => ({ code: employee(item.employee_id)?.employee_code ?? '', name: nameOf(item.employee_id), totals: item.totals }));
    const blob = new Blob([summaryCsv(header, rows)], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `attendance-${month}.csv`;
    document.body.append(link);
    link.click();
    link.remove();
    URL.revokeObjectURL(url);
    setExporting(false);
  }

  if (list.state.status === 'loading') return <LoadingState lines={8} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  // usePaged types the page generically; the first page is the full summary (with `computed_to`).
  const { computed_to } = list.state.data as AttendanceSummary;
  const caption = t('summary.caption', { month: monthLabel(month) });

  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground" role="status">
          {computed_to ? t('summary.computedTo', { date: dates.civil(computed_to) }) : t('summary.notStarted')}
        </p>
        <Button type="button" variant="outline" onClick={() => void exportCsv()} disabled={exporting || list.items.length === 0}>
          <DownloadIcon aria-hidden="true" />
          {exporting ? t('summary.exporting') : t('summary.export')}
        </Button>
      </div>
      {exportFailure ? <SaveFailureMessage failure={exportFailure} /> : null}
      {directory.truncated ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('board.truncated')}
        </InlineMessage>
      ) : null}
      {list.items.length === 0 ? (
        <EmptyState icon={TableIcon} title={t('summary.emptyTitle')} description={t('summary.empty')} />
      ) : (
        <>
          <TableRegion label={caption}>
            <table className="w-full text-sm">
              <caption className="sr-only">{caption}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={timeThClasses}>{t('col.employee')}</th>
                  {SUMMARY_COLUMNS.map((column) => (
                    <th key={column} scope="col" className={timeThClasses}>
                      {t(`summary.col.${column}`)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {list.items.map((item) => (
                  <tr key={item.employee_id} className="border-t border-border">
                    <th scope="row" className={timeThClasses}>
                      <Link href={TIME_PATHS.employeeMonth(item.employee_id, month)} className="text-primary underline-offset-4 hover:underline">
                        {nameOf(item.employee_id)}
                      </Link>
                      {employee(item.employee_id) ? (
                        <span className="block text-xs font-normal text-muted-foreground">
                          <Ltr>{employee(item.employee_id)!.employee_code}</Ltr>
                        </span>
                      ) : null}
                    </th>
                    {SUMMARY_COLUMNS.map((column) => (
                      <td
                        key={column}
                        className={`${timeTdClasses} tabular-nums ${column === 'late_minutes' && item.totals.late_minutes > 0 ? 'font-semibold text-warning-fg' : ''}`}
                      >
                        {column === 'worked_minutes' ? <Ltr>{formatDuration(item.totals.worked_minutes)}</Ltr> : item.totals[column]}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}
