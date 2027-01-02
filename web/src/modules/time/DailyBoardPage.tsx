import { UsersIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { Badge, FilterTabs, Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '@/modules/people/peopleApi';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { BOARD_BUCKETS, type BoardBucket, boardBucket, countBuckets, saudiTimeOf, yesterdayOf } from './timeModel';
import { TIME_PATHS } from './paths';
import { timeApi } from './timeApi';
import type { AttendanceDay, PunchRecord } from './timeTypes';
import { BUCKET_LOOK, Clock, DayStatusBadge, Minutes, NoDeductionNote, timeTdClasses, timeThClasses, useEmployeeDirectory } from './timeUi';
import { isMocked, isOutside } from './punchPlaces/punchFactsModel';
import { type BatchItem, useBatchLoad } from './useBatchLoad';
import { useTimeTranslation } from './useTimeTranslation';

/**
 * `/time/board` — one day for everyone: on time / late / absent / on leave. Past days are the
 * computed attendance (backend D3: computed up to yesterday, so yesterday is the default). Today is
 * "live": the punches recorded so far (checked in / not yet).
 */
export function DailyBoardPage() {
  const { t } = useTimeTranslation();
  const today = useTodayCivilDate();
  const client = useApiClient();
  const pick = usePick();
  const [date, setDate] = useState(() => yesterdayOf(today));
  const [unit, setUnit] = useState('');
  const directory = useEmployeeDirectory({ activeOnly: true });
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const unitList = units.state.status === 'ready' ? units.state.data.items : [];
  const live = date === today;

  return (
    <>
      <PageHeader title={t('board.title')} subtitle={t('board.subtitle')} />
      <div className="mb-4 grid grid-cols-1 items-end gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <Field label={t('board.date')} hint={live ? t('board.liveHint') : t('board.computedHint')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              dir="ltr"
              name="date"
              max={today}
              value={date}
              onChange={(event) => event.target.value && setDate(event.target.value > today ? today : event.target.value)}
            />
          )}
        </Field>
        <Field label={t('board.unit')}>
          {(control) => (
            <Select {...control} name="org_unit_id" value={unit} onChange={(event) => setUnit(event.target.value)}>
              <option value="">{t('board.allUnits')}</option>
              {unitList.map((item) => (
                <option key={item.id} value={item.id}>
                  {pick(item.name_ar, item.name_en)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant={live ? 'secondary' : 'outline'} aria-pressed={live} onClick={() => setDate(today)}>
            {t('board.today')}
          </Button>
          <Button
            type="button"
            variant={date === yesterdayOf(today) ? 'secondary' : 'outline'}
            aria-pressed={date === yesterdayOf(today)}
            onClick={() => setDate(yesterdayOf(today))}
          >
            {t('board.yesterday')}
          </Button>
        </div>
      </div>
      {directory.people.state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : directory.people.state.status === 'failed' ? (
        <ApiFailureState failure={directory.people.state.failure} onRetry={directory.people.reload} />
      ) : (
        <>
          {directory.truncated ? (
            <InlineMessage tone="warning" role="status" className="mb-4">
              {t('board.truncated')}
            </InlineMessage>
          ) : null}
          {(() => {
            const employees = directory.list.filter((employee) => !unit || employee.org_unit_id === unit);
            if (employees.length === 0) {
              return <EmptyState icon={UsersIcon} title={t('board.emptyTitle')} description={t('board.empty')} />;
            }
            return live ? <LiveBoard key={date} employees={employees} date={date} /> : <DayBoard key={date} employees={employees} date={date} />;
          })()}
        </>
      )}
    </>
  );
}

function Tiles({ counts, labels }: { counts: Record<string, number>; labels: ReadonlyArray<{ key: string; label: string; bucket: BoardBucket }> }) {
  return (
    <dl className="mb-4 grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
      {labels.map(({ key, label, bucket }) => {
        const look = BUCKET_LOOK[bucket];
        return (
          <div key={key} className="rounded-card border border-border bg-card p-4">
            <dt className="text-xs text-muted-foreground">
              <Badge tone={look.tone} icon={look.icon}>
                {label}
              </Badge>
            </dt>
            <dd className="mt-2 text-2xl font-semibold tabular-nums">{counts[key] ?? 0}</dd>
          </div>
        );
      })}
    </dl>
  );
}

function Progress({ loaded, total, failed, onRetry }: { loaded: number; total: number; failed: number; onRetry: () => void }) {
  const { t } = useTimeTranslation();
  return (
    <div role="status" aria-live="polite" className="mb-4 flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
      {loaded < total ? <span>{t('board.loading', { loaded, total })}</span> : null}
      {failed > 0 ? (
        <>
          <span>{t('board.someFailed', { n: failed })}</span>
          <Button type="button" size="sm" variant="outline" onClick={onRetry}>
            {t('common.retry')}
          </Button>
        </>
      ) : null}
    </div>
  );
}

type Filter = 'all' | BoardBucket;

/** A computed day: buckets from each employee's attendance day. */
function DayBoard({ employees, date }: { employees: readonly DirectoryEmployee[]; date: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const [filter, setFilter] = useState<Filter>('all');
  const batch = useBatchLoad(
    employees.map((employee) => employee.id),
    (id) => timeApi.employeeAttendance(client, id, date, date),
    [client, date],
  );
  const dayOf = (id: string): AttendanceDay | null | 'failed' | undefined => {
    const item: BatchItem<{ days: AttendanceDay[] }> | undefined = batch.results.get(id);
    if (!item) return undefined;
    if (item.status === 'failed') return 'failed';
    return item.data.days[0] ?? null;
  };
  const days = employees.map((employee) => dayOf(employee.id)).filter((day): day is AttendanceDay => Boolean(day) && day !== 'failed');
  const counts = countBuckets(days);
  const rows = employees.filter((employee) => {
    if (filter === 'all') return true;
    const day = dayOf(employee.id);
    return day && day !== 'failed' && boardBucket(day) === filter;
  });
  const labels = BOARD_BUCKETS.map((bucket) => ({ key: bucket, bucket, label: t(`board.bucket.${bucket}`) }));

  return (
    <>
      <h2 className="mb-3 text-base font-semibold">{dates.civil(date)}</h2>
      <Tiles counts={counts} labels={labels} />
      <Progress loaded={batch.results.size} total={employees.length} failed={batch.failed} onRetry={batch.retry} />
      <FilterTabs
        label={t('board.filter')}
        value={filter}
        onChange={setFilter}
        tabs={[{ key: 'all', label: t('board.all') }, ...labels.map(({ bucket, label }) => ({ key: bucket, label }))]}
      />
      {rows.length === 0 && batch.done ? (
        <EmptyState icon={UsersIcon} title={t('board.noneTitle')} description={t('board.none')} />
      ) : (
        <TableRegion label={t('board.caption', { date: dates.civil(date) })}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('board.caption', { date: dates.civil(date) })}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={timeThClasses}>{t('col.employee')}</th>
                <th scope="col" className={timeThClasses}>{t('col.status')}</th>
                <th scope="col" className={timeThClasses}>{t('col.in')}</th>
                <th scope="col" className={timeThClasses}>{t('col.out')}</th>
                <th scope="col" className={timeThClasses}>{t('col.late')}</th>
                <th scope="col" className={timeThClasses}>{t('col.early')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((employee) => {
                const day = dayOf(employee.id);
                const name = pick(employee.full_name_ar, employee.full_name_en);
                return (
                  <tr key={employee.id} className="border-t border-border">
                    <th scope="row" className={timeThClasses}>
                      <Link href={TIME_PATHS.employeeMonth(employee.id, date.slice(0, 7))} className="text-primary underline-offset-4 hover:underline">
                        {name}
                      </Link>
                      <span className="block text-xs font-normal text-muted-foreground">
                        <Ltr>{employee.employee_code}</Ltr>
                      </span>
                    </th>
                    {day === undefined ? (
                      <td colSpan={5} className={`${timeTdClasses} text-muted-foreground`}>
                        {t('board.loadingCell')}
                      </td>
                    ) : day === 'failed' ? (
                      <td colSpan={5} className={`${timeTdClasses} text-muted-foreground`}>
                        {t('board.failedCell')}
                      </td>
                    ) : day === null ? (
                      <td colSpan={5} className={`${timeTdClasses} text-muted-foreground`}>
                        {t('board.notComputed')}
                      </td>
                    ) : (
                      <>
                        <td className={timeTdClasses}>
                          <DayStatusBadge day={day} />
                          {day.missing_punch ? <span className="block text-xs text-muted-foreground">{t('day.missingPunch')}</span> : null}
                          <NoDeductionNote day={day} />
                        </td>
                        <td className={timeTdClasses}>
                          <Clock instant={day.check_in} />
                        </td>
                        <td className={timeTdClasses}>
                          <Clock instant={day.check_out} />
                        </td>
                        <td className={timeTdClasses}>
                          <Minutes value={day.late_minutes} />
                        </td>
                        <td className={timeTdClasses}>
                          <Minutes value={day.early_leave_minutes} />
                        </td>
                      </>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
    </>
  );
}

type LiveFilter = 'all' | 'in' | 'notYet' | 'outside' | 'mocked';

/**
 * Today, live: who has punched in so far (first in / last out). Late and absent are known after the day ends.
 * Self-punches outside the fence and with a mocked position are counted and can be filtered (T-0242 W3); a position
 * is never shown here (one punch at a time on the punches page, with its own right).
 */
function LiveBoard({ employees, date }: { employees: readonly DirectoryEmployee[]; date: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [filter, setFilter] = useState<LiveFilter>('all');
  const batch = useBatchLoad(
    employees.map((employee) => employee.id),
    (id) => timeApi.listPunches(client, { employee_id: id, from: date, to: date }),
    [client, date],
  );
  const punchesOf = (id: string): PunchRecord[] | 'failed' | undefined => {
    const item = batch.results.get(id);
    if (!item) return undefined;
    return item.status === 'failed' ? 'failed' : item.data.items;
  };
  const isIn = (id: string) => {
    const punches = punchesOf(id);
    return Array.isArray(punches) && punches.length > 0;
  };
  const has = (id: string, test: (punch: PunchRecord) => boolean) => {
    const punches = punchesOf(id);
    return Array.isArray(punches) && punches.some(test);
  };
  const loaded = employees.filter((employee) => Array.isArray(punchesOf(employee.id)));
  const inCount = loaded.filter((employee) => isIn(employee.id)).length;
  const loadedPunches = loaded.flatMap((employee) => punchesOf(employee.id) as PunchRecord[]);
  const outsideCount = loadedPunches.filter(isOutside).length;
  const mockedCount = loadedPunches.filter(isMocked).length;
  const rows = employees.filter((employee) => {
    if (filter === 'all') return true;
    if (filter === 'in') return isIn(employee.id);
    if (filter === 'outside') return has(employee.id, isOutside);
    if (filter === 'mocked') return has(employee.id, isMocked);
    return Array.isArray(punchesOf(employee.id)) && !isIn(employee.id);
  });

  return (
    <>
      <InlineMessage tone="info" className="mb-4">
        {t('board.liveNote')}
      </InlineMessage>
      <Tiles
        counts={{ in: inCount, notYet: loaded.length - inCount, outside: outsideCount, mocked: mockedCount }}
        labels={[
          { key: 'in', label: t('board.live.in'), bucket: 'onTime' },
          { key: 'notYet', label: t('board.live.notYet'), bucket: 'off' },
          { key: 'outside', label: t('punchView.board.outside'), bucket: 'late' },
          { key: 'mocked', label: t('punchView.board.mocked'), bucket: 'absent' },
        ]}
      />
      <Progress loaded={batch.results.size} total={employees.length} failed={batch.failed} onRetry={batch.retry} />
      <FilterTabs
        label={t('board.filter')}
        value={filter}
        onChange={setFilter}
        tabs={[
          { key: 'all', label: t('board.all') },
          { key: 'in', label: t('board.live.in') },
          { key: 'notYet', label: t('board.live.notYet') },
          { key: 'outside', label: t('punchView.filters.outside') },
          { key: 'mocked', label: t('punchView.filters.mocked') },
        ]}
      />
      <TableRegion label={t('board.liveCaption')}>
        <table className="w-full text-sm">
          <caption className="sr-only">{t('board.liveCaption')}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={timeThClasses}>{t('col.employee')}</th>
              <th scope="col" className={timeThClasses}>{t('col.firstIn')}</th>
              <th scope="col" className={timeThClasses}>{t('col.lastOut')}</th>
              <th scope="col" className={timeThClasses}>{t('col.punches')}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((employee) => {
              const punches = punchesOf(employee.id);
              const firstIn = Array.isArray(punches) ? punches.find((punch) => punch.direction === 'IN') : undefined;
              const lastOut = Array.isArray(punches) ? [...punches].reverse().find((punch) => punch.direction === 'OUT') : undefined;
              return (
                <tr key={employee.id} className="border-t border-border">
                  <th scope="row" className={timeThClasses}>
                    {pick(employee.full_name_ar, employee.full_name_en)}
                    <span className="block text-xs font-normal text-muted-foreground">
                      <Ltr>{employee.employee_code}</Ltr>
                    </span>
                  </th>
                  {punches === undefined ? (
                    <td colSpan={3} className={`${timeTdClasses} text-muted-foreground`}>
                      {t('board.loadingCell')}
                    </td>
                  ) : punches === 'failed' ? (
                    <td colSpan={3} className={`${timeTdClasses} text-muted-foreground`}>
                      {t('board.failedCell')}
                    </td>
                  ) : (
                    <>
                      <td className={timeTdClasses}>
                        {firstIn ? <Clock instant={firstIn.punched_at} /> : <span className="text-muted-foreground">{t('board.live.notYet')}</span>}
                      </td>
                      <td className={timeTdClasses}>
                        <Clock instant={lastOut?.punched_at} />
                      </td>
                      <td className={timeTdClasses}>
                        {punches.length === 0 ? (
                          <span className="text-muted-foreground">—</span>
                        ) : (
                          <ul className="flex flex-wrap gap-x-3 gap-y-1">
                            {punches.map((punch) => (
                              <li key={punch.id}>
                                <Ltr>{saudiTimeOf(punch.punched_at)}</Ltr> {t(`direction.${punch.direction}`)}
                                {isOutside(punch) ? <span className="text-warning-fg"> · {t('punchView.short.outside')}</span> : null}
                                {isMocked(punch) ? <span className="text-danger-fg"> · {t('punchView.short.mocked')}</span> : null}
                              </li>
                            ))}
                          </ul>
                        )}
                      </td>
                    </>
                  )}
                </tr>
              );
            })}
          </tbody>
        </table>
      </TableRegion>
    </>
  );
}
