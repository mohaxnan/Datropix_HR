import { BriefcaseIcon, PlusIcon, SearchIcon, UsersIcon } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button, buttonVariants } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { CancelDialog } from '@/modules/approvals/RequestDialogs';
import { FilterTabs, LoadMore, Notice, TableRegion, tdClasses, thClasses, useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { ForChosenEmployee } from '@/modules/people/ForChosenEmployee';
import { EmployeeSelect, useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { SetTripAmountDialog } from './SetTripAmountDialog';
import { TripAmount, TripDayLines, TripStatusBadge, TripWithdrawalNote, WithdrawTripDialog, useAllowanceNames, useTripDays } from './TripParts';
import { TripRequestDialog } from './TripRequestDialog';
import { TRIPS_PATHS } from './paths';
import { TRIP_STATUSES, chosenOf, needsAmount } from './tripModel';
import type { Trip, TripStatus } from './tripTypes';
import { type TripQuery, tripsApi } from './tripsApi';
import { useTripsTranslation } from './useTripsTranslation';
import { mayOpenTripPolicies } from './ways';

const useTrips = (query: Omit<TripQuery, 'cursor'>) => {
  const client = useApiClient();
  const { employee_id, status, q, needs_amount } = query;
  return usePaged((cursor) => tripsApi.list(client, { employee_id, status, q, needs_amount, cursor }), [client, employee_id, status, q, needs_amount]);
};

/** `/trips/mine`: the reader's own business trips, and asking for one (`?ask=1` opens the form). */
export function MyTripsPage() {
  const { t } = useTripsTranslation();
  const me = useMyEmployee();
  if (me.state.status === 'loading') return <LoadingState lines={5} />;
  if (me.state.status === 'failed') return <ApiFailureState failure={me.state.failure} onRetry={me.reload} />;
  const id = me.state.data.employee_id;
  if (id) return <MyTrips employeeId={id} />;
  return (
    <>
      <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} />
      <InlineMessage tone="info">{t('mine.notLinked')}</InlineMessage>
    </>
  );
}

function MyTrips({ employeeId }: { employeeId: string }) {
  const { t } = useTripsTranslation();
  const list = useTrips({ employee_id: employeeId });
  const ask = new URLSearchParams(useLocationSearch()).get('ask') === '1';
  const [notice, setNotice] = useState<string | null>(null);
  const may = list.state.status === 'ready' && list.state.data.may_request;
  const open = (asking: boolean) => navigate(asking ? TRIPS_PATHS.ask : TRIPS_PATHS.mine, { replace: true });
  const button = may ? (
    <Button type="button" onClick={() => open(true)}>
      <PlusIcon aria-hidden="true" />
      {t('mine.ask')}
    </Button>
  ) : null;
  return (
    <>
      <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} actions={button} />
      <Notice text={notice} />
      {ask && list.state.status === 'ready' && !may ? (
        <InlineMessage tone="warning" role="alert" className="mb-4">
          {t('mine.notAllowed')}
        </InlineMessage>
      ) : null}
      <Trips list={list} myId={employeeId} withEmployee={false} empty={{ title: t('mine.emptyTitle'), text: t(may ? 'mine.empty' : 'mine.emptyRead') }} onNotice={setNotice} />
      {ask && may ? (
        <TripRequestDialog
          onBehalf={false}
          ownId={employeeId}
          onDoubt={list.reload}
          onClose={() => open(false)}
          onSubmitted={() => {
            open(false);
            list.reload();
            setNotice(t('sent'));
          }}
        />
      ) : null}
    </>
  );
}

type Filter = TripStatus | 'ALL' | 'NO_AMOUNT';

/** `/trips/manage`: the business trips of the employees, and asking for one of them (`?for=` opens the form for him). */
export function TripsPage() {
  const { t } = useTripsTranslation();
  const { can } = usePermissions();
  const mayPolicies = mayOpenTripPolicies(can);
  const mayFile = can(PERMISSION.tripRequestOnBehalf);
  // Those who can type one: what waits for them is found in one press.
  const filters: readonly Filter[] = ['ALL', ...(can(PERMISSION.tripManage) && can(PERMISSION.payrollRunRead) ? (['NO_AMOUNT'] as const) : []), ...TRIP_STATUSES];
  const directory = useEmployeeDirectory();
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const [filter, setFilter] = useState<Filter>('ALL');
  const [employee, setEmployee] = useState('');
  const [typed, setTyped] = useState('');
  const [q, setQ] = useState('');
  const [asking, setAsking] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  /** Counts up when a request was sent: the list is read again. */
  const [round, setRound] = useState(0);
  const loaded = directory.people.state.status === 'ready' ? directory.people.state.data : null;
  // Without a chosen employee the server answers who reads only his team, or some employees, with his own trips: he chooses first.
  const some = loaded?.scope === 'team' || loaded?.limited === true;
  const choose = some && !employee;
  const again = () => setRound((n) => n + 1);

  function search(event: FormEvent) {
    event.preventDefault();
    setQ(typed.trim());
  }
  const sent = (done: () => void) => () => {
    done();
    again();
    setNotice(t('sent'));
  };

  return (
    <>
      <PageHeader
        title={t('manage.title')}
        subtitle={t('manage.subtitle')}
        actions={
          <>
            {mayPolicies ? (
              <Link href={TRIPS_PATHS.policies} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')}>
                {t('manage.policies')}
              </Link>
            ) : null}
            {mayFile ? (
              <Button type="button" onClick={() => setAsking(true)}>
                <PlusIcon aria-hidden="true" />
                {t('manage.ask')}
              </Button>
            ) : null}
          </>
        }
      />
      <ForChosenEmployee path={TRIPS_PATHS.manage} allowed={mayFile}>
        {(one, clear) => <TripRequestDialog onBehalf employee={one} onDoubt={again} onClose={clear} onSubmitted={sent(clear)} />}
      </ForChosenEmployee>
      <Notice text={notice} />
      <div className="mb-4 flex flex-wrap items-end gap-4">
        {loaded && loaded.items.length > 0 ? (
          <Field label={t('col.employee')} className="w-full max-w-xs">
            {(control) => <EmployeeSelect control={control} name="employee" employees={directory.list} value={employee} onChange={setEmployee} placeholder={t(some ? 'form.chooseEmployee' : 'manage.everybody')} />}
          </Field>
        ) : null}
        {choose ? null : (
          <form role="search" onSubmit={search} className="flex w-full max-w-xs items-end gap-2">
            <Field label={t('manage.search')} className="flex-1">
              {(control) => <Input {...control} type="search" name="q" maxLength={100} autoComplete="off" value={typed} onChange={(event) => {
                setTyped(event.target.value);
                if (!event.target.value) setQ('');
              }} />}
            </Field>
            <Button type="submit" variant="outline" size="icon" aria-label={t('manage.find')}>
              <SearchIcon aria-hidden="true" />
            </Button>
          </form>
        )}
      </div>
      {directory.people.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : choose ? (
        <EmptyState icon={UsersIcon} title={t('manage.chooseTitle')} description={t('manage.choose')} />
      ) : (
        <>
          <FilterTabs label={t('manage.filter')} tabs={filters.map((key) => ({ key, label: key === 'ALL' ? t('manage.all') : key === 'NO_AMOUNT' ? t('manage.noAmount') : t(`status.${key}`) }))} value={filter} onChange={setFilter} />
          <StaffTrips key={round} query={{ employee_id: employee || undefined, ...(filter === 'NO_AMOUNT' ? { needs_amount: true } : { status: filter === 'ALL' ? undefined : filter }), q: q || undefined }} myId={myId} onNotice={setNotice} />
        </>
      )}
      {asking ? <TripRequestDialog onBehalf onDoubt={again} onClose={() => setAsking(false)} onSubmitted={sent(() => setAsking(false))} /> : null}
    </>
  );
}

function StaffTrips({ query, myId, onNotice }: { query: Omit<TripQuery, 'cursor'>; myId: string | null; onNotice: (text: string) => void }) {
  const { t } = useTripsTranslation();
  const list = useTrips(query);
  const filtered = Object.values(query).some(Boolean);
  return (
    <>
      {list.state.status === 'ready' && list.items.length > 0 ? (
        <p role="status" className="mb-2 text-sm text-muted-foreground">
          {t('manage.total', { n: list.state.data.total })}
        </p>
      ) : null}
      <Trips list={list} myId={myId} withEmployee empty={{ title: t(filtered ? 'manage.emptyFiltered' : 'manage.emptyTitle'), text: t(filtered ? 'manage.emptyFilteredHint' : 'manage.empty') }} onNotice={onNotice} />
    </>
  );
}

/** The rows with what the reader may do to each. */
function Trips({
  list,
  myId,
  withEmployee,
  empty,
  onNotice,
}: {
  list: ReturnType<typeof useTrips>;
  myId: string | null;
  withEmployee: boolean;
  empty: { title: string; text: string };
  onNotice: (text: string) => void;
}) {
  const { t } = useTripsTranslation();
  const [withdrawing, setWithdrawing] = useState<Trip | null>(null);
  const [cancelling, setCancelling] = useState<Trip | null>(null);
  const [changing, setChanging] = useState<Trip | null>(null);
  const replace = (trip: Trip) => list.update((items) => items.map((item) => (item.id === trip.id ? trip : item)));

  if (list.state.status === 'loading') return <LoadingState lines={5} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  if (list.items.length === 0) return <EmptyState icon={BriefcaseIcon} title={empty.title} description={empty.text} />;
  return (
    <>
      <TripsTable trips={list.items} withEmployee={withEmployee} onWithdraw={setWithdrawing} onCancel={setCancelling} onAmount={setChanging} />
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      {withdrawing ? (
        <WithdrawTripDialog
          trip={withdrawing}
          own={withdrawing.employee.id === myId}
          onClose={(stale) => {
            setWithdrawing(null);
            if (stale) list.reload();
          }}
          onWithdrawn={(trip) => {
            setWithdrawing(null);
            replace(trip);
            onNotice(t('withdraw.done'));
          }}
        />
      ) : null}
      {changing ? (
        <SetTripAmountDialog
          trip={changing}
          onClose={(stale) => {
            setChanging(null);
            if (stale) list.reload();
          }}
          onSaved={(trip) => {
            setChanging(null);
            replace(trip);
            onNotice(t('setAmount.done'));
          }}
        />
      ) : null}
      {cancelling?.approval_request_id ? (
        <CancelDialog
          request={{ id: cancelling.approval_request_id }}
          onClose={() => setCancelling(null)}
          onStale={() => {
            setCancelling(null);
            list.reload();
          }}
          onCancelled={() => {
            // The trip follows its request a moment later (worker), so the row is changed here.
            replace({ ...cancelling, status: 'CANCELLED', problem: null, may_change_amount: false });
            setCancelling(null);
            onNotice(t('cancelled'));
          }}
        />
      ) : null}
    </>
  );
}

function TripsTable({ trips, withEmployee, onWithdraw, onCancel, onAmount }: { trips: readonly Trip[]; withEmployee: boolean } & Record<'onWithdraw' | 'onCancel' | 'onAmount', (trip: Trip) => void>) {
  const { t } = useTripsTranslation();
  const pick = usePick();
  const days = useTripDays();
  const names = useAllowanceNames();
  const me = useMyMembershipId();
  const caption = t(withEmployee ? 'manage.caption' : 'mine.caption');
  return (
    <TableRegion label={caption}>
      <table className="stack-table w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {withEmployee ? (
              <th scope="col" className={thClasses}>
                {t('col.employee')}
              </th>
            ) : null}
            {(['trip', 'days', 'allowances', 'status', 'amount'] as const).map((key) => (
              <th key={key} scope="col" className={thClasses}>
                {t(`col.${key}`)}
              </th>
            ))}
            <th scope="col" className={thClasses}>
              <span className="sr-only">{t('col.actions')}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {trips.map((trip) => {
            const person = pick(trip.employee.full_name_ar, trip.employee.full_name_en);
            const which = { city: trip.city.name, days: days(trip), name: person };
            const of = (key: string) => t(`${key}${withEmployee ? 'Staff' : ''}`, which);
            const chosen = chosenOf(trip.allowances);
            const request = trip.approval_request_id;
            return (
              <tr key={trip.id} className="border-t border-border">
                {withEmployee ? (
                  <th scope="row" className={thClasses}>
                    {person}
                    <span className="block text-xs text-muted-foreground">
                      <bdi dir="ltr" className="font-mono">
                        {trip.employee.employee_code}
                      </bdi>
                    </span>
                  </th>
                ) : null}
                <td data-label={t('col.trip')} className={tdClasses}>
                  {request ? (
                    <Link href={APPROVALS_PATHS.request(request)} className="font-medium text-primary underline-offset-4 hover:underline" aria-label={of('row.open')}>
                      {trip.city.name}
                    </Link>
                  ) : (
                    <span className="font-medium">{trip.city.name}</span>
                  )}
                  <span className="block max-w-xs break-words text-muted-foreground">{trip.purpose}</span>
                </td>
                <td data-label={t('col.days')} className={tdClasses}>
                  <TripDayLines trip={trip} />
                </td>
                <td data-label={t('col.allowances')} className={tdClasses}>
                  {chosen.length > 0 ? names(chosen) : t('noAllowance')}
                </td>
                <td data-label={t('col.status')} className={tdClasses}>
                  <TripStatusBadge status={trip.status} />
                  {needsAmount(trip) ? <span className="mt-1 block max-w-xs text-xs text-muted-foreground">{t('row.needsAmount')}</span> : null}
                  {trip.withdrawal ? (
                    <div className="mt-1 max-w-xs text-xs text-muted-foreground">
                      <TripWithdrawalNote trip={trip} />
                    </div>
                  ) : null}
                </td>
                <td data-label={t('col.amount')} className={tdClasses}>
                  <TripAmount trip={trip} />
                </td>
                <td className={cn(tdClasses, 'space-y-2')}>
                  {trip.may_change_amount ? (
                    <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-label={of('row.amountOf')} onClick={() => onAmount(trip)}>
                      {t('row.amount')}
                    </Button>
                  ) : null}{' '}
                  {trip.status === 'PENDING' && request && me !== null && trip.requested_by_membership_id === me ? (
                    <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-label={of('row.cancelOf')} onClick={() => onCancel(trip)}>
                      {t('row.cancel')}
                    </Button>
                  ) : null}
                  {trip.may_withdraw ? (
                    <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-label={of('row.withdrawOf')} onClick={() => onWithdraw(trip)}>
                      {t('row.withdraw')}
                    </Button>
                  ) : null}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}
