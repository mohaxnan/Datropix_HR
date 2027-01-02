import { type ReactNode, useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { NotSet, Notice } from '@/modules/approvals/approvalsUi';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { useMyEmployee } from '@/modules/time/timeUi';
import { SetTripAmountDialog } from './SetTripAmountDialog';
import { TripAmount, TripAmountNote, TripNoAmount, TripStatusBadge, TripWithdrawalNote, TripWorkingTable, WithdrawTripDialog, useAllowanceNames, useTripDays } from './TripParts';
import { chosenOf, needsAmount, paidOutside, readTripFacts } from './tripModel';
import type { Trip } from './tripTypes';
import { tripsApi } from './tripsApi';
import { useTripsTranslation } from './useTripsTranslation';

const NO_RECORD: ClientResult<null> = { data: null, response: new Response() };

/**
 * Request detail of a business trip (T-0270): who, where, when, which allowances and what the trip pays. City, days and allowances also
 * stand in the request itself, so they are there when the trip cannot be read. A trip without an amount is approved all the same: it says
 * that nothing is paid until HR types one.
 */
export function TripApprovalDetails({ request, employeeName }: { request: ApprovalRequest; employeeName: string }) {
  const { t } = useTripsTranslation();
  const client = useApiClient();
  const days = useTripDays();
  const names = useAllowanceNames();
  const me = useMyEmployee();
  const headingId = useId();
  const [withdrawing, setWithdrawing] = useState(false);
  const [changing, setChanging] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const id = request.entity_ref;
  // A decision changes the trip too, so it is read again with the state of the request.
  const record = useApiLoad<Trip | null>(() => (id ? tripsApi.get(client, id) : Promise.resolve(NO_RECORD)), [client, id, request.status]);
  const trip = record.state.status === 'ready' ? record.state.data : null;
  const facts = readTripFacts(request.facts);
  const chosen = trip ? chosenOf(trip.allowances) : facts.allowances;
  // The decision reaches the trip a moment later: until then its old state would contradict the request.
  const applying = trip?.status === 'PENDING' && (request.status === 'APPROVED' || request.status === 'REJECTED' || request.status === 'CANCELLED');
  const waits = request.status === 'IN_APPROVAL' || request.status === 'RETURNED';

  const when = trip ?? (facts.first_day && facts.last_day && facts.days ? { first_day: facts.first_day, last_day: facts.last_day, calendar_days: facts.days } : null);
  const items: Array<{ label: string; value: ReactNode }> = [
    { label: t('col.employee'), value: employeeName },
    { label: t('col.city'), value: trip?.city.name ?? facts.city },
    { label: t('col.days'), value: when ? days(when) : null },
    { label: t('form.allowances'), value: chosen.length > 0 ? names(chosen) : t('noAllowance') },
    ...(trip
      ? [
          { label: t('form.purpose'), value: <span className="break-words">{trip.purpose}</span> },
          ...(applying
            ? []
            : [
                { label: t('col.status'), value: <TripStatusBadge status={trip.status} /> },
                { label: t('col.amount'), value: <TripAmount trip={trip} /> },
              ]),
        ]
      : []),
  ];

  return (
    <section aria-labelledby={headingId} className="mb-6 flex flex-col gap-4 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="text-base font-semibold">
        {t('detail.title')}
      </h2>
      <Notice text={notice} />
      {trip?.withdrawal ? (
        <InlineMessage tone="warning">
          <TripWithdrawalNote trip={trip} />
        </InlineMessage>
      ) : null}
      {trip && needsAmount(trip) && !applying ? <TripNoAmount trip={trip} /> : null}
      <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2">
        {items.map(({ label, value }) => (
          <div key={label} className="flex flex-col gap-1">
            <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
            <dd className="text-sm">{value ?? <NotSet />}</dd>
          </div>
        ))}
      </dl>
      {trip?.terms && trip.working && !applying ? <TripWorkingTable terms={trip.terms} working={trip.working} trip={trip} /> : null}
      {trip ? <TripAmountNote trip={trip} /> : null}
      {record.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('detail.reading')}</p> : null}
      {record.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t('detail.unavailable')}</p>
          {record.state.failure.kind === 'error' && record.state.failure.code !== 'NOT_FOUND' ? (
            <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={record.reload}>
              {t('retry')}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
      {applying ? <p className="text-sm text-muted-foreground">{t('detail.applying')}</p> : null}
      {waits ? <p className="text-xs text-muted-foreground">{t(trip && paidOutside(trip) ? 'detail.effectOutside' : 'detail.effect')}</p> : null}
      {trip && !applying ? (
        <div className="flex flex-wrap gap-2 empty:hidden">
          {trip.may_change_amount ? (
            <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={() => setChanging(true)}>
              {t('row.amount')}
            </Button>
          ) : null}
          {trip.may_withdraw ? (
            <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={() => setWithdrawing(true)}>
              {t('row.withdraw')}
            </Button>
          ) : null}
        </div>
      ) : null}
      {changing && trip ? (
        <SetTripAmountDialog
          trip={trip}
          onClose={(stale) => {
            setChanging(false);
            if (stale) record.reload();
          }}
          onSaved={(now) => {
            setChanging(false);
            record.setData(now);
            setNotice(t('setAmount.done'));
          }}
        />
      ) : null}
      {withdrawing && trip ? (
        <WithdrawTripDialog
          trip={trip}
          own={me.state.status === 'ready' && me.state.data.employee_id === trip.employee.id}
          onClose={(stale) => {
            setWithdrawing(false);
            if (stale) record.reload();
          }}
          onWithdrawn={(withdrawn) => {
            setWithdrawing(false);
            record.setData(withdrawn);
            setNotice(t('withdraw.done'));
          }}
        />
      ) : null}
    </section>
  );
}
