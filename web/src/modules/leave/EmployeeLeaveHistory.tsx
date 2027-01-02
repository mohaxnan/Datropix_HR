import { type ReactNode, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { FilterTabs, LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import {
  type HistoryFilters,
  LEAVE_TIMES,
  type LeaveTime,
  type TypeTotal,
  filterHistory,
  inOrder,
  readLeaveHistory,
  timeOf,
  totalsOf,
  typesOf,
  yearsOf,
} from './leaveHistoryModel';
import type { LeaveRequest } from './leaveTypes';
import { Days, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { LeaveRequestTable } from './MyLeavePage';
import { useLeaveTranslation } from './useLeaveTranslation';

const TITLE_ID = 'employee-leave-history';
/** Rows shown before "show more": a person of many years has a long list. */
const ROWS = 15;
const NO_FILTERS: HistoryFilters = { year: '', type: '' };

/**
 * The leave history in the employee file (T-0200): every request of his, now, planned, past and closed (refused or
 * cancelled), filtered by year and type, with the days per type. Reads, fails and is denied on its own, like the
 * other parts of the «الإجازات» tab.
 */
export function EmployeeLeaveHistory({ employee }: { employee: EntitlementEmployee }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => readLeaveHistory(client, employee.id), [client, employee.id]);

  let body: ReactNode;
  if (state.status === 'loading') body = <LoadingState lines={4} />;
  else if (state.status === 'failed') {
    body =
      state.failure.kind === 'denied' ? (
        <InlineMessage tone="info">{t('history.denied')}</InlineMessage>
      ) : (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      );
  } else {
    const history = state.data;
    body = (
      <>
        {history.complete ? null : (
          <InlineMessage tone="warning" role="status">
            <span className="flex flex-wrap items-center justify-between gap-2">
              <span>{t('history.incomplete')}</span>
              <Button type="button" variant="outline" size="sm" onClick={reload}>
                {t('calendar.reload')}
              </Button>
            </span>
          </InlineMessage>
        )}
        <History
          key={employee.id}
          items={history.items}
          complete={history.complete}
          me={employee.self ? employee.id : null}
          onChanged={(changed) => setData({ ...history, items: history.items.map((one) => (one.id === changed.id ? changed : one)) })}
        />
      </>
    );
  }
  return (
    <section aria-labelledby={TITLE_ID} className="flex flex-col gap-4">
      <h2 id={TITLE_ID} className="text-lg font-semibold">
        {t('history.title')}
      </h2>
      {body}
    </section>
  );
}

function History({
  items,
  complete,
  me,
  onChanged,
}: {
  items: readonly LeaveRequest[];
  complete: boolean;
  me: string | null;
  onChanged: (request: LeaveRequest) => void;
}) {
  const { t } = useLeaveTranslation();
  const today = useTodayCivilDate();
  const leaveTypes = useLeaveTypes();
  const [filters, setFilters] = useState(NO_FILTERS);
  const [time, setTime] = useState<LeaveTime | 'all'>('all');
  const [shown, setShown] = useState(ROWS);

  if (items.length === 0) {
    return <LeaveRequestTable requests={[]} typeName={leaveTypes.name} caption={t('history.title')} emptyText={t('history.empty')} me={me} onChanged={onChanged} />;
  }

  const matching = filterHistory(items, filters);
  const count = (key: LeaveTime) => matching.filter((request) => timeOf(request, today) === key).length;
  const rows = inOrder(time === 'all' ? matching : matching.filter((request) => timeOf(request, today) === time), time);
  const filtered = filters.year !== '' || filters.type !== '';
  const label = (key: LeaveTime | 'all', n: number) => `${t(`history.time.${key}`)} (${n})`;
  const filter = (part: Partial<HistoryFilters>) => {
    setFilters((prev) => ({ ...prev, ...part }));
    setShown(ROWS);
  };

  return (
    <>
      <div className="flex flex-wrap items-end gap-4">
        <Field label={t('history.year')} className="w-full sm:w-48">
          {(control) => (
            <Select {...control} name="history-year" value={filters.year} onChange={(event) => filter({ year: event.target.value })}>
              <option value="">{t('history.allYears')}</option>
              {yearsOf(items).map((year) => (
                <option key={year} value={year}>
                  {year}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('col.type')} className="w-full sm:w-64">
          {(control) => (
            <Select {...control} name="history-type" value={filters.type} onChange={(event) => filter({ type: event.target.value })}>
              <option value="">{t('history.allTypes')}</option>
              {typesOf(items).map((code) => (
                <option key={code} value={code}>
                  {leaveTypes.name(code)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {filtered ? (
          <Button type="button" variant="ghost" onClick={() => filter(NO_FILTERS)}>
            {t('history.clear')}
          </Button>
        ) : null}
      </div>
      <Totals totals={totalsOf(matching, filters.year, today)} year={filters.year} complete={complete} typeName={leaveTypes.name} />
      <div>
        <FilterTabs
          label={t('history.time.label')}
          value={time}
          onChange={(next) => {
            setTime(next);
            setShown(ROWS);
          }}
          tabs={[
            { key: 'all' as const, label: label('all', matching.length) },
            ...LEAVE_TIMES.map((key) => ({ key, label: label(key, count(key)) })),
          ]}
        />
        <LeaveRequestTable
          requests={rows.slice(0, shown)}
          typeName={leaveTypes.name}
          caption={t('history.title')}
          emptyText={t(filtered ? 'history.emptyFiltered' : 'history.emptyTime')}
          me={me}
          onChanged={onChanged}
        />
        <LoadMore hasMore={rows.length > shown} loading={false} failure={null} onClick={() => setShown((n) => n + ROWS)} />
      </div>
    </>
  );
}

/** Days per type under the filters. Refused and cancelled requests took no day and are not in it. */
function Totals({ totals, year, complete, typeName }: { totals: readonly TypeTotal[]; year: string; complete: boolean; typeName: (code: string) => string }) {
  const { t } = useLeaveTranslation();
  if (totals.length === 0) return null;
  const caption = year ? t('history.totalsOf', { year }) : t('history.totals');
  const undivided = totals.reduce((sum, total) => sum + total.undivided, 0);
  return (
    <div>
      <h3 className="mb-2 text-sm font-semibold">{caption}</h3>
      <TableRegion label={caption}>
        <table className="stack-table w-full text-sm">
          <caption className="sr-only">{caption}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={leaveThClasses}>{t('col.type')}</th>
              <th scope="col" className={leaveThClasses}>{t('history.taken')}</th>
              <th scope="col" className={leaveThClasses}>{t('history.coming')}</th>
              <th scope="col" className={leaveThClasses}>{t('history.pending')}</th>
            </tr>
          </thead>
          <tbody>
            {totals.map((total) => (
              <tr key={total.code} className="border-t border-border">
                <th scope="row" className={leaveThClasses}>{typeName(total.code)}</th>
                {([['taken', total.takenX100], ['coming', total.comingX100], ['pending', total.pendingX100]] as const).map(([key, x100]) => (
                  <td key={key} data-label={t(`history.${key}`)} className={leaveTdClasses}>{x100 === 0 ? <span className="text-muted-foreground">—</span> : <Days x100={x100} />}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </TableRegion>
      <p className="mt-2 text-xs text-muted-foreground">
        {t('history.totalsNote')}
        {complete ? null : ` ${t('history.totalsIncomplete')}`}
        {undivided > 0 ? ` ${t('history.undivided', { count: undivided, year })}` : null}
      </p>
    </div>
  );
}
