import { AlarmClockOffIcon, CircleCheckIcon, ClockIcon } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { Badge, FilterTabs, FormDialog, LoadMore, Notice, TableRegion, useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { monthOf } from '@/modules/leave/leaveModel';
import { peopleApi } from '@/modules/people/peopleApi';
import { addDays } from '@datropix/date-utils';
import { OUTSIDE_RANGE_DAYS, outsideRangeError, refusedAcceptance } from './outsidePunchesModel';
import { TIME_PATHS } from './paths';
import { RadioGroup, callNoContent } from './scheduleUi';
import { saudiDateOf } from './timeModel';
import { timeApi } from './timeApi';
import type { OutsidePunch, OutsidePunchState } from './timeTypes';
import { Clock, DayStatusBadge, EmployeeSelect, timeTdClasses, timeThClasses, useEmployeeDirectory } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

type StateFilter = OutsidePunchState | 'all';
const STATE_FILTERS: readonly StateFilter[] = ['OPEN', 'ACCEPTED', 'all'];

type Filters = { employee_id: string; from: string; to: string };
type Directory = ReturnType<typeof useEmployeeDirectory>;
type Asked = { action: 'accept' | 'takeBack'; punch: OutsidePunch };

/** The punches no punch window took (T-0255): why, and the day HR accepts one for. Nothing counts until then. */
export function OutsidePunchesView({ employee, days }: { employee: string | null; days: { from: string; to: string } | null }) {
  const { t } = useTimeTranslation();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory();
  const [draft, setDraft] = useState<Filters>({ employee_id: employee ?? '', ...(days ?? { from: addDays(today, 1 - OUTSIDE_RANGE_DAYS), to: today }) });
  const [query, setQuery] = useState(draft);
  const [state, setState] = useState<StateFilter>('OPEN');
  const [rangeError, setRangeError] = useState<string | null>(null);

  function apply(event: FormEvent) {
    event.preventDefault();
    const error = outsideRangeError(draft.from, draft.to);
    setRangeError(error);
    if (!error) setQuery({ ...draft });
  }

  const dayField = (field: 'from' | 'to') => (
    <Field label={t(`punches.filter.${field}`)} hint={field === 'to' ? t('outsideWindow.rangeHint') : undefined}>
      {(control) => (
        <Input
          {...control}
          type="date"
          dir="ltr"
          name={field}
          max={today}
          value={draft[field]}
          onChange={(event) => setDraft((prev) => ({ ...prev, [field]: event.target.value }))}
        />
      )}
    </Field>
  );

  return (
    <>
      <p className="mb-4 text-sm text-muted-foreground">{t('outsideWindow.about')}</p>
      <form onSubmit={apply} className="mb-4 grid grid-cols-1 items-start gap-4 sm:grid-cols-2 lg:grid-cols-4" role="search">
        <Field label={t('punches.filter.employee')}>
          {(control) => (
            <EmployeeSelect
              control={control}
              employees={directory.list}
              value={draft.employee_id}
              onChange={(id) => setDraft((prev) => ({ ...prev, employee_id: id }))}
              placeholder={t('outsideWindow.everybody')}
            />
          )}
        </Field>
        {dayField('from')}
        {dayField('to')}
        <Button type="submit" className="justify-self-start lg:mt-7">
          {t('punches.filter.show')}
        </Button>
      </form>
      {rangeError ? (
        <InlineMessage tone="danger" role="alert" className="mb-4">
          {t(rangeError)}
        </InlineMessage>
      ) : null}
      <FilterTabs
        label={t('outsideWindow.filter')}
        value={state}
        onChange={setState}
        tabs={STATE_FILTERS.map((key) => ({ key, label: t(`outsideWindow.filters.${key}`) }))}
      />
      <OutsideTable query={query} state={state} directory={directory} />
    </>
  );
}

function OutsideTable({ query, state, directory }: { query: Filters; state: StateFilter; directory: Directory }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const list = usePaged(
    (cursor) => timeApi.listOutsidePunches(client, { ...query, state: state === 'all' ? undefined : state, cursor }),
    [client, query, state],
  );
  const [asked, setAsked] = useState<Asked | null>(null);
  const [notice, setNotice] = useState<{ text: string; tone: 'success' | 'warning' } | null>(null);

  function settled(punch: OutsidePunch, text: string) {
    setAsked(null);
    setNotice({ text, tone: 'success' });
    const leaves = state !== 'all' && punch.state !== state;
    list.update((items) => (leaves ? items.filter((one) => one.punch_id !== punch.punch_id) : items.map((one) => (one.punch_id === punch.punch_id ? punch : one))));
  }

  /** Somebody else was quicker, or a window has the punch by now: the list is read again. */
  function overtaken(text: string) {
    setAsked(null);
    setNotice({ text, tone: 'warning' });
    list.reload();
  }

  const day = (punch: OutsidePunch) => dates.civil(punch.work_date);
  return (
    <>
      <Notice text={notice?.text ?? null} tone={notice?.tone} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        list.hasMore ? null : (
          <EmptyState icon={AlarmClockOffIcon} title={t('outsideWindow.emptyTitle')} description={t(`outsideWindow.empty.${state}`)} />
        )
      ) : (
        <TableRegion label={t('outsideWindow.caption')}>
          <table className="stack-table w-full text-sm">
            <caption className="sr-only">{t('outsideWindow.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={timeThClasses}>{t('punches.filter.employee')}</th>
                <th scope="col" className={timeThClasses}>{t('outsideWindow.col.punch')}</th>
                <th scope="col" className={timeThClasses}>{t('punches.col.direction')}</th>
                <th scope="col" className={timeThClasses}>{t('punches.col.source')}</th>
                <th scope="col" className={timeThClasses}>{t('outsideWindow.col.reason')}</th>
                <th scope="col" className={timeThClasses}>{t('outsideWindow.col.state')}</th>
                <th scope="col" className={timeThClasses}>
                  <span className="sr-only">{t('punchView.col.actions')}</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {list.items.map((punch) => (
                <tr key={punch.punch_id} className="border-t border-border">
                  <th scope="row" className={`${timeThClasses} align-top`}>
                    <Link
                      href={TIME_PATHS.employeeMonth(punch.employee_id, monthOf(punch.work_date))}
                      className="text-primary underline-offset-4 hover:underline"
                    >
                      <PersonName id={punch.employee_id} directory={directory} />
                    </Link>
                  </th>
                  <td className={timeTdClasses} data-label={t('outsideWindow.col.punch')}>
                    <span className="whitespace-nowrap">
                      {dates.civil(saudiDateOf(punch.punched_at))} · <Clock instant={punch.punched_at} />
                    </span>
                  </td>
                  <td className={timeTdClasses} data-label={t('punches.col.direction')}>{t(`direction.${punch.direction}`)}</td>
                  <td className={timeTdClasses} data-label={t('punches.col.source')}>{t(`source.${punch.source}`)}</td>
                  <td className={timeTdClasses} data-label={t('outsideWindow.col.reason')}>{t(`outsideWindow.reason.${punch.reason ?? 'NONE'}`)}</td>
                  <td className={timeTdClasses} data-label={t('outsideWindow.col.state')}>
                    {punch.state === 'ACCEPTED' ? (
                      <>
                        <Badge tone="success" icon={CircleCheckIcon}>{t('outsideWindow.accepted')}</Badge>
                        <AcceptedLine punch={punch} day={day(punch)} />
                      </>
                    ) : (
                      <Badge tone="warning" icon={ClockIcon}>{t('outsideWindow.open')}</Badge>
                    )}
                  </td>
                  <td className={timeTdClasses}>
                    <ActionButton punch={punch} onAsk={setAsked} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      {asked?.action === 'accept' ? (
        <AcceptDialog
          punch={asked.punch}
          directory={directory}
          onClose={() => setAsked(null)}
          onDone={(punch) => settled(punch, t('outsideWindow.acceptedNotice', { date: day(punch) }))}
          onOvertaken={overtaken}
        />
      ) : asked ? (
        <TakeBackDialog
          punch={asked.punch}
          directory={directory}
          onClose={() => setAsked(null)}
          onDone={() => {
            // The answer is empty, and the day a waiting punch is shown on is the server's: the list is read again.
            setAsked(null);
            setNotice({ text: t('outsideWindow.takenBackNotice'), tone: 'success' });
            list.reload();
          }}
          onOvertaken={overtaken}
        />
      ) : null}
    </>
  );
}

function ActionButton({ punch, onAsk }: { punch: OutsidePunch; onAsk: (asked: Asked) => void }) {
  const { t } = useTimeTranslation();
  const action = punch.state === 'OPEN' ? 'accept' : 'takeBack';
  return (
    <Button type="button" size="sm" variant="outline" className="max-sm:min-h-11" onClick={() => onAsk({ action, punch })}>
      {t(`outsideWindow.${action}`)}
    </Button>
  );
}

/** The day it counts for, and who accepted it when; the server sends a membership, so another user has no name here. */
function AcceptedLine({ punch, day }: { punch: OutsidePunch; day: string }) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  const me = useMyMembershipId();
  return (
    <span className="mt-1 block text-xs text-muted-foreground">
      {t('outsideWindow.countsFor', { date: day })}
      {punch.accepted_at ? (
        <span className="block">
          {t(me !== null && me === punch.accepted_by_membership_id ? 'outsideWindow.byYou' : 'outsideWindow.byOther', { at: dates.instant(punch.accepted_at) })}
        </span>
      ) : null}
    </span>
  );
}

/** From the list the pickers use, else from his own record: the list holds one page of a large company. */
function PersonName({ id, directory }: { id: string; directory: Directory }) {
  const known = directory.name(id);
  if (known) return <>{known}</>;
  return directory.people.state.status === 'loading' ? <span aria-hidden="true">…</span> : <ReadName id={id} />;
}

function ReadName({ id }: { id: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const { state } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  return <>{state.status === 'ready' ? pick(state.data.full_name_ar, state.data.full_name_en) : state.status === 'loading' ? '…' : t('common.unknownEmployee')}</>;
}

type DialogProps<T> = {
  punch: OutsidePunch;
  directory: Directory;
  onClose: () => void;
  onDone: (punch: T) => void;
  onOvertaken: (text: string) => void;
};

function PunchLine({ punch, directory }: { punch: OutsidePunch; directory: Directory }) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  return (
    <span>
      <PersonName id={punch.employee_id} directory={directory} /> · {t(`direction.${punch.direction}`)} · {dates.civil(saudiDateOf(punch.punched_at))} ·{' '}
      <Clock instant={punch.punched_at} />
    </span>
  );
}

/** Which day the punch counts for: its own, or the day before (a night shift, a late check-out), with both as they are now. */
function AcceptDialog({ punch, directory, onClose, onDone, onOvertaken }: DialogProps<OutsidePunch>) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const choices = [...punch.accept_for].sort();
  const [day, setDay] = useState(punch.work_date);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => timeApi.acceptOutsidePunch(client, punch.punch_id, day));
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else {
      const refused = refusedAcceptance(outcome.failure);
      if (refused) onOvertaken(t(refused));
      else setFailure(outcome.failure);
    }
    return false;
  }

  return (
    <FormDialog
      title={t('outsideWindow.acceptTitle')}
      description={<PunchLine punch={punch} directory={directory} />}
      saving={saving}
      failure={failure}
      denied={t('outsideWindow.denied')}
      hasErrors={false}
      submitLabel={t('outsideWindow.accept')}
      onClose={onClose}
      onSubmit={submit}
    >
      <p className="text-sm">{t(`outsideWindow.why.${punch.reason ?? 'NONE'}`)}</p>
      <RadioGroup
        legend={t('outsideWindow.forDay')}
        name="work_date"
        value={day}
        onChange={setDay}
        options={choices.map((date) => ({ value: date, label: dates.civil(date) }))}
      />
      <DaysNow employeeId={punch.employee_id} days={choices} />
      <InlineMessage tone="info">{t('outsideWindow.effect')}</InlineMessage>
    </FormDialog>
  );
}

/** The two days as they are counted now, so that the choice is not made blind. The server counts up to yesterday. */
function DaysNow({ employeeId, days }: { employeeId: string; days: readonly string[] }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [from, to] = [days[0] ?? '', days.at(-1) ?? ''];
  const { state } = useApiLoad(() => timeApi.employeeAttendance(client, employeeId, from, to), [client, employeeId, from, to]);
  if (state.status === 'loading') return <LoadingState lines={2} />;
  if (state.status === 'failed') return <p className="text-sm text-muted-foreground">{t('outsideWindow.daysUnknown')}</p>;
  return (
    <section aria-labelledby="outside-days-now" className="text-sm">
      <h3 id="outside-days-now" className="mb-2 font-medium">{t('outsideWindow.daysNow')}</h3>
      <ul className="flex flex-col gap-2">
        {days.map((date) => {
          const day = state.data.days.find((one) => one.date === date);
          return (
            <li key={date} className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span>{dates.civil(date)}</span>
              {day ? <DayStatusBadge day={day} /> : <span className="text-muted-foreground">{t('board.notComputed')}</span>}
              {day?.check_in || day?.check_out ? (
                <span>
                  {t('direction.IN')} <Clock instant={day.check_in} /> · {t('direction.OUT')} <Clock instant={day.check_out} />
                </span>
              ) : null}
              {day?.missing_punch ? <span className="text-muted-foreground">{t('day.missingPunch')}</span> : null}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function TakeBackDialog({ punch, directory, onClose, onDone, onOvertaken }: DialogProps<void>) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit() {
    setSaving(true);
    setFailure(null);
    const refused = await callNoContent(() => timeApi.takeBackOutsidePunch(client, punch.punch_id));
    setSaving(false);
    if (!refused) onDone();
    else if (refused.code === 'NOT_FOUND') onOvertaken(t('outsideWindow.refused.NOT_ACCEPTED'));
    else setFailure(refused);
    return false;
  }

  return (
    <FormDialog
      title={t('outsideWindow.takeBackTitle')}
      description={<PunchLine punch={punch} directory={directory} />}
      saving={saving}
      failure={failure}
      denied={t('outsideWindow.denied')}
      hasErrors={false}
      submitLabel={t('outsideWindow.takeBack')}
      onClose={onClose}
      onSubmit={submit}
    >
      <p className="text-sm">{t(punch.reason === null ? 'outsideWindow.takeBackInside' : 'outsideWindow.takeBackEffect', { date: dates.civil(punch.work_date) })}</p>
    </FormDialog>
  );
}
