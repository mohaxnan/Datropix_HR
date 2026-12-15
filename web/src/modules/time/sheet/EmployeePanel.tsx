import { useCallback, useMemo, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, type ClientResult, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FilterTabs, Ltr } from '@/modules/approvals/approvalsUi';
import { TIME_PATHS } from '../paths';
import { callNoContent } from '../scheduleUi';
import { timeApi } from '../timeApi';
import type { AttendanceDay } from '../timeTypes';
import { DayStatusBadge, useMonthLabel } from '../timeUi';
import { ItemRow } from './ItemRow';
import { ExcludeDialog } from './SheetDialogs';
import { SHEET_MAX, sheetApi } from './sheetApi';
import { itemKey } from './sheetModel';
import type { SheetEmployee, SheetItem, SheetTotals } from './sheetTypes';
import { MessageBar, PersonStateBadge, useFollowChanges, useSheet, useSheetAccess, useSheetList, useSheetText } from './sheetUi';
import { useItemActions } from './useItemActions';
import { useSheetTranslation } from './useSheetTranslation';

interface Month {
  person: SheetEmployee | null;
  days: AttendanceDay[];
  items: SheetItem[];
}

const OK = (data: { items: Month[]; page: { has_more: boolean } }): ClientResult<{ items: Month[]; page: { has_more: boolean } }> => ({
  data,
  response: new Response(null, { status: 200 }),
});

/**
 * One person's month beside the list, so HR never loses its place: his totals, every judged day, and on
 * each day the row that needs a decision or the decision taken.
 */
export function EmployeePanel({ employee, onClose }: { employee: SheetEmployee['employee']; onClose: () => void }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheetKey, sheet, say, changed, message } = useSheet();
  const { canDecide } = useSheetAccess();
  const text = useSheetText();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const rootRef = useRef<HTMLDivElement>(null);
  const [opener] = useState(() => document.activeElement);
  const [view, setView] = useState<'notes' | 'all'>('notes');
  const [excluding, setExcluding] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const name = text.name(employee);

  // One list of one "month": the same quiet re-reading as the other lists.
  const load = async (): Promise<ClientResult<{ items: Month[]; page: { has_more: boolean } }>> => {
    const items = (query: Parameters<typeof sheetApi.items>[2]) =>
      callApi(() => sheetApi.items(client, sheetKey, { ...query, employee_id: employee.id, limit: SHEET_MAX }));
    const none: CallOutcome<{ days: AttendanceDay[] }> = { ok: true, data: { days: [] } };
    const { computed_to, from } = sheet;
    const [people, days, ...rows] = await Promise.all([
      // The employee list has no filter by id: his number finds him.
      callApi(() => sheetApi.employees(client, sheetKey, { q: employee.employee_code, limit: SHEET_MAX })),
      computed_to ? callApi(() => timeApi.employeeAttendance(client, employee.id, from, computed_to)) : Promise.resolve(none),
      items({ state: 'OPEN' }),
      items({ state: 'DECIDED' }),
      items({ state: 'SETTLED' }),
      items({ group: 'POLICY' }),
    ]);
    const failed = [people, days, ...rows].find((outcome) => !outcome.ok);
    if (failed && !failed.ok) {
      const status = failed.failure.kind === 'denied' ? 403 : failed.failure.kind === 'unauthenticated' ? 401 : 500;
      const { code, requestId, details } = failed.failure;
      return { error: { error: { code, message: code, request_id: requestId, details } }, response: new Response(null, { status }) };
    }
    return OK({
      items: [
        {
          person: people.ok ? (people.data.items.find((row) => row.employee.id === employee.id) ?? null) : null,
          days: days.ok ? days.data.days : [],
          items: rows.flatMap((outcome) => (outcome.ok ? outcome.data.items : [])),
        },
      ],
      page: { has_more: false },
    });
  };
  const list = useSheetList<Month>(load, [client, sheetKey.entity, sheetKey.month, employee.id, sheet.computed_to]);
  const { refresh, update } = list;
  useFollowChanges('panel', refresh);
  const month = list.state.status === 'ready' ? list.state.rows[0] : undefined;

  const focusRow = useCallback((key: string | null) => {
    window.setTimeout(() => {
      const root = rootRef.current;
      const row = key ? [...(root?.querySelectorAll<HTMLElement>('[data-row]') ?? [])].find((el) => el.dataset.row === key) : null;
      (row?.querySelector<HTMLElement>('[data-main]') ?? root)?.focus();
    }, 0);
  }, []);
  const actions = useItemActions({
    source: 'panel',
    focusRow,
    onFresh: (fresh) =>
      update((months) =>
        months.map((m) => ({ ...m, items: m.items.map((item) => (itemKey(item) === itemKey(fresh) ? fresh : item)) })),
      ),
    onSettled: (item) => void refresh().then(() => focusRow(itemKey(item))),
  });

  async function putBack() {
    setBusy(true);
    setFailure(null);
    const outcome = await callNoContent(() => sheetApi.include(client, sheetKey, employee.id));
    setBusy(false);
    if (outcome) {
      setFailure(outcome);
      return;
    }
    say({ tone: 'success', text: t('saved.included', { name }) });
    changed('exclusion');
  }

  const byDate = useMemo(() => {
    const map = new Map<string, SheetItem[]>();
    for (const item of month?.items ?? []) map.set(item.work_date, [...(map.get(item.work_date) ?? []), item]);
    return map;
  }, [month]);
  const days = (month?.days ?? []).filter((day) => view === 'all' || byDate.has(day.date));
  const person = month?.person ?? null;

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent
        closeLabel={t('panel.close')}
        className="max-w-3xl"
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <div className="flex flex-col gap-1 border-b border-border px-4 py-4 sm:px-6">
          <DialogTitle>{name}</DialogTitle>
          <DialogDescription>
            <Ltr>{employee.employee_code}</Ltr> · {t('panel.description', { month: monthLabel(sheetKey.month) })}
          </DialogDescription>
          <div className="mt-2 flex flex-wrap items-center gap-3">
            {person ? <PersonStateBadge person={person} /> : null}
            <Link href={TIME_PATHS.employeeMonth(employee.id, sheetKey.month)} className="text-sm text-primary underline-offset-4 hover:underline">
              {t('panel.fullMonth')}
            </Link>
            {person && canDecide && !person.own_record ? (
              person.exclusion ? (
                <Button type="button" size="sm" variant="outline" disabled={busy} onClick={() => void putBack()}>
                  {busy ? t('act.saving') : t('act.include')}
                </Button>
              ) : (
                <Button type="button" size="sm" variant="outline" onClick={() => setExcluding(true)}>
                  {t('act.exclude')}
                </Button>
              )
            ) : null}
          </div>
        </div>
        <div ref={rootRef} tabIndex={-1} className="flex min-h-0 grow flex-col gap-5 overflow-y-auto px-4 py-4 outline-none sm:px-6">
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          {person?.exclusion ? (
            <InlineMessage tone="info">
              <p>{t('exclude.band', { reason: person.exclusion.reason })}</p>
              {person.exclusion.excluded_by ? (
                <p className="mt-1 text-xs">
                  {t('exclude.by', { name: text.name(person.exclusion.excluded_by), date: dates.instant(person.exclusion.excluded_at) })}
                </p>
              ) : null}
            </InlineMessage>
          ) : null}
          {list.state.status === 'loading' ? (
            <LoadingState lines={8} />
          ) : list.state.status === 'failed' ? (
            <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
          ) : (
            <>
              {person ? <Totals totals={person.totals} /> : null}
              <section aria-labelledby="sheet-panel-days">
                <h3 id="sheet-panel-days" className="mb-3 text-base font-semibold">
                  {t('panel.days')}
                </h3>
                <FilterTabs
                  label={t('panel.days')}
                  tabs={[
                    { key: 'notes', label: t('panel.notes') },
                    { key: 'all', label: t('panel.all') },
                  ]}
                  value={view}
                  onChange={setView}
                />
                {days.length === 0 ? (
                  <p className="text-sm text-muted-foreground">{t(month?.days.length ? 'panel.noNotes' : 'panel.noDays')}</p>
                ) : (
                  <ul className="flex flex-col gap-2">
                    {days.map((day) => {
                      const rows = byDate.get(day.date) ?? [];
                      return (
                        <li key={day.date} className="rounded-card border border-border bg-card">
                          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-2 text-sm">
                            <span className="font-medium">{text.day(day.date)}</span>
                            <DayStatusBadge day={day} />
                            <span className="text-muted-foreground">{text.times(day.check_in ?? null, day.check_out ?? null).join(' · ')}</span>
                          </div>
                          {rows.length > 0 ? (
                            <ul className="border-t border-border">
                              {rows.map((item) => {
                                const key = itemKey(item);
                                return (
                                  <ItemRow
                                    key={key}
                                    item={item}
                                    note={actions.notes.get(key)}
                                    busy={actions.busy === key}
                                    run={actions.run}
                                    giveOpinion={actions.giveOpinion}
                                  />
                                );
                              })}
                            </ul>
                          ) : null}
                        </li>
                      );
                    })}
                  </ul>
                )}
              </section>
            </>
          )}
        </div>
        {/* The page behind is hidden while the panel is open, so the last message shows here too. */}
        <div className={message ? 'border-t border-border px-4 py-3 sm:px-6' : undefined}>
          <MessageBar />
        </div>
        {excluding ? (
          <ExcludeDialog
            person={employee}
            onClose={() => setExcluding(false)}
            onDone={() => {
              setExcluding(false);
              say({ tone: 'success', text: t('saved.excluded', { name }) });
              changed('exclusion');
            }}
          />
        ) : null}
        {actions.dialog}
      </DrawerContent>
    </Dialog>
  );
}

function Totals({ totals }: { totals: SheetTotals }) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const days: Array<[string, number]> = [
    [t('people.col.scheduled'), totals.scheduled_days],
    [t('people.col.present'), totals.present_days],
    [t('people.col.absent'), totals.absent_days],
    [t('people.col.excused'), totals.excused_days],
    [t('people.col.leave'), totals.leave_days],
    [t('people.col.missing'), totals.missing_punch_days],
  ];
  const minutes: Array<[string, number]> = [
    [t('people.col.late'), totals.late_minutes],
    [t('people.col.early'), totals.early_leave_minutes],
    [t('people.col.short'), totals.short_minutes],
    [t('people.col.waived'), totals.waived_minutes],
    [t('people.col.overtime'), totals.overtime_accepted_minutes],
    [t('people.col.waiting'), totals.overtime_waiting_minutes],
    [t('people.col.refused'), totals.overtime_refused_minutes],
  ];
  // Work days and present days always; the rest only when there is something to say.
  const shown: Array<[string, string]> = [
    ...days.filter(([, value], index) => index < 2 || value > 0).map(([label, value]): [string, string] => [label, String(value)]),
    ...minutes.filter(([, value]) => value > 0).map(([label, value]): [string, string] => [label, text.duration(value)]),
  ];
  return (
    <section aria-labelledby="sheet-panel-totals">
      <h3 id="sheet-panel-totals" className="mb-3 text-base font-semibold">
        {t('panel.totals')}
      </h3>
      <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        {shown.map(([label, value]) => (
          <div key={label} className="rounded-input border border-border p-3">
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-1 text-sm font-semibold tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
