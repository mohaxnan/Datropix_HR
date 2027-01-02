import { BanIcon, CheckIcon, ClockIcon, Undo2Icon, XIcon } from 'lucide-react';
import { type ComponentProps, useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, FormDialog, useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { ALLOWANCES, FIELD_OF, TEXT, WITHDRAW_REFUSED, type WithdrawRefusal, fits, paidOutside, typedAmount } from './tripModel';
import type { Trip, TripAllowance, TripStatus, TripTerms, TripWorking } from './tripTypes';
import { tripsApi } from './tripsApi';
import { useTripsTranslation } from './useTripsTranslation';

/** The page that adds people and cities to the trip policies. */
const POLICIES = '/admin/settings/pay-components?tab=expenses&policy=trip';

const LOOK: Record<TripStatus, Pick<ComponentProps<typeof Badge>, 'tone' | 'icon'>> = {
  PENDING: { tone: 'warning', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CheckIcon },
  REJECTED: { tone: 'danger', icon: XIcon },
  CANCELLED: { tone: 'muted', icon: BanIcon },
  WITHDRAWN: { tone: 'muted', icon: Undo2Icon },
};

/** Icon shape + words, never colour alone. */
export function TripStatusBadge({ status }: { status: TripStatus }) {
  const { t } = useTripsTranslation();
  return <Badge {...LOOK[status]}>{t(`status.${status}`)}</Badge>;
}

export function Sar({ halalas }: { halalas: number }) {
  const { t } = useTripsTranslation();
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{formatSar(halalas)}</bdi> {t('sar')}
    </span>
  );
}

/** «10 January 2027 – 12 January 2027 · 3 days», or the one day. */
export function useTripDays() {
  const { t } = useTripsTranslation();
  const dates = useDateFormatters();
  return ({ first_day: first, last_day: last, calendar_days: n }: Pick<Trip, 'first_day' | 'last_day' | 'calendar_days'>) =>
    first === last ? t('days.one', { day: dates.civil(first) }) : t('days.range', { first: dates.civil(first), last: dates.civil(last), n });
}

/** The same in a narrow column: each day on its own line. */
export function TripDayLines({ trip }: { trip: Pick<Trip, 'first_day' | 'last_day' | 'calendar_days'> }) {
  const { t } = useTripsTranslation();
  const dates = useDateFormatters();
  const { first_day: first, last_day: last, calendar_days: n } = trip;
  if (first === last) return <>{t('days.one', { day: dates.civil(first) })}</>;
  return (
    <>
      <span className="block">{t('days.from', { day: dates.civil(first) })}</span>
      <span className="block">{t('days.to', { day: dates.civil(last) })}</span>
      <span className="block text-xs text-muted-foreground">{t('days.count', { n })}</span>
    </>
  );
}

export function useAllowanceNames() {
  const { t } = useTripsTranslation();
  return (codes: readonly TripAllowance[]) => codes.map((code) => t(`allowance.${code}`)).join(t('separator'));
}

/** What the trip pays, and how far that is: never a number of our own. */
export function TripAmount({ trip }: { trip: Trip }) {
  const { t } = useTripsTranslation();
  const month = useMonthLabel();
  if (trip.status !== 'PENDING' && trip.status !== 'APPROVED' && trip.status !== 'WITHDRAWN') return <>—</>;
  if (!trip.amounts_shown) return <span className="text-muted-foreground">{t('amount.hidden')}</span>;
  const outside = paidOutside(trip) && trip.status !== 'WITHDRAWN' ? <span className="block text-xs text-muted-foreground">{t('amount.paidOutside')}</span> : null;
  if (trip.amount === null)
    return (
      <>
        <span className="text-muted-foreground">{t('amount.none')}</span>
        {outside}
      </>
    );
  if (trip.status === 'PENDING')
    return (
      <>
        <Sar halalas={trip.amount} />
        <span className="block text-xs text-muted-foreground">{t(typedAmount(trip) === null ? 'amount.expected' : 'amount.typed')}</span>
        {outside}
      </>
    );
  const paid = trip.amount > 0 && trip.status === 'APPROVED' && !outside;
  return (
    <>
      <Sar halalas={trip.amount} />
      {paid ? (
        <span className="block text-xs text-muted-foreground">
          {trip.payment ? t(`amount.way.${trip.payment.way}`, { month: month(trip.payment.month) }) : t(trip.in_settlement ? 'amount.inSettlement' : 'amount.noRun')}
        </span>
      ) : null}
      {outside}
      {trip.status === 'WITHDRAWN' && trip.amount > 0 ? <span className="block text-xs text-muted-foreground">{t('amount.withdrawn')}</span> : null}
    </>
  );
}

/** What the policy says of the city for one day, as it is written there: for who asks for a trip. */
export function TripTermsList({ terms }: { terms: TripTerms }) {
  const { t } = useTripsTranslation();
  const { destination: place } = terms;
  return (
    <section aria-label={t('terms.title')} className="flex flex-col gap-2 rounded-card border border-border bg-muted px-4 py-3 text-sm">
      <p className="font-medium">{t('terms.policy', { name: terms.policy.name, city: place.city_name })}</p>
      <dl className="grid grid-cols-2 gap-x-6 gap-y-2 sm:grid-cols-5">
        {ALLOWANCES.map((one) => (
          <div key={one}>
            <dt className="text-xs text-muted-foreground">{t(`allowance.${one}`)}</dt>
            <dd>
              <Sar halalas={place[FIELD_OF[one]]} />
            </dd>
          </div>
        ))}
        <div>
          <dt className="text-xs text-muted-foreground">{t('terms.travelDays')}</dt>
          <dd className="tabular-nums">{place.travel_days === 0 ? t('terms.noLimit') : place.travel_days}</dd>
        </div>
        <div>
          <dt className="text-xs text-muted-foreground">{t('terms.basis')}</dt>
          <dd>{t(`terms.basisOf.${terms.stay_basis}`)}</dd>
        </div>
      </dl>
      <p className="text-xs text-muted-foreground">{t('terms.note')}</p>
    </section>
  );
}

function PoliciesLink() {
  const { t } = useTripsTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.payrollComponentManage)) return null;
  return (
    <Link href={POLICIES} className="font-medium underline underline-offset-4">
      {t('needsAmount.toPolicies')}
    </Link>
  );
}

/** Nobody has an amount for it: why, that it is approved all the same, and that nothing is paid until HR types one. */
export function TripNoAmount({ trip }: { trip: Pick<Trip, 'problem' | 'status'> }) {
  const { t } = useTripsTranslation();
  if (!trip.problem) return null;
  const waiting = trip.status === 'PENDING';
  return (
    <InlineMessage tone="warning">
      <p className="font-medium">{t('needsAmount.title')}</p>
      <p className="mt-1">{t(`needsAmount.why.${trip.problem}`)}</p>
      <p className="mt-1">
        {t(waiting ? 'needsAmount.waiting' : 'needsAmount.approved')} {waiting ? <PoliciesLink /> : null}
      </p>
    </InlineMessage>
  );
}

/** How the policy's amount comes about: each chosen allowance by its days or nights, as the server worked it out. */
export function TripWorkingTable({ terms, working, trip }: { terms: TripTerms; working: TripWorking; trip: Pick<Trip, 'calendar_days' | 'status' | 'amount_change'> }) {
  const { t } = useTripsTranslation();
  const limit = terms.destination.travel_days;
  const head = 'pb-1 text-start text-xs font-normal text-muted-foreground';
  return (
    <section aria-label={t('working.title')} className="flex flex-col gap-2 rounded-card border border-border bg-muted px-4 py-3 text-sm">
      <p className="font-medium">{t('terms.policy', { name: terms.policy.name, city: terms.destination.city_name })}</p>
      {working.parts.length > 0 ? (
        <table className="w-full">
          <caption className="sr-only">{t('working.title')}</caption>
          <thead>
            <tr>
              <th scope="col" className={head}>{t('working.allowance')}</th>
              <th scope="col" className={head}>{t('working.rate')}</th>
              <th scope="col" className={head}>{t('working.units')}</th>
              <th scope="col" className={cn(head, 'text-end')}>{t('col.amount')}</th>
            </tr>
          </thead>
          <tbody>
            {working.parts.map(({ allowance, rate, units, amount }) => (
              <tr key={allowance} className="border-t border-border">
                <th scope="row" className="py-1.5 pe-2 text-start font-normal">{t(`allowance.${allowance}`)}</th>
                <td className="py-1.5 pe-2 tabular-nums">
                  <bdi dir="ltr">{formatSar(rate)}</bdi>
                </td>
                <td className="py-1.5 pe-2">{t(allowance === 'ACCOMMODATION' && terms.stay_basis === 'PER_NIGHT' ? 'working.nights' : 'working.days', { n: units })}</td>
                <td className="py-1.5 text-end tabular-nums">
                  <bdi dir="ltr">{formatSar(amount)}</bdi>
                </td>
              </tr>
            ))}
          </tbody>
          <tfoot>
            <tr className="border-t border-border font-medium">
              <th scope="row" colSpan={3} className="py-1.5 pe-2 text-start font-medium">{t('working.total')}</th>
              <td className="py-1.5 text-end">
                <Sar halalas={working.total} />
              </td>
            </tr>
          </tfoot>
        </table>
      ) : (
        <p>{t('form.noAllowance')}</p>
      )}
      {working.counted_days < trip.calendar_days ? <p>{t('working.limited', { n: working.counted_days, all: trip.calendar_days, limit })}</p> : null}
      {typedAmount(trip) !== null ? <p>{t('working.notPaid')}</p> : null}
      <p className="text-xs text-muted-foreground">{t(trip.status === 'PENDING' ? 'working.noteNow' : 'working.noteThen')}</p>
    </section>
  );
}

/** What HR said about the amount, who and when, and why. */
export function TripAmountNote({ trip }: { trip: Trip }) {
  const { t } = useTripsTranslation();
  const dates = useDateFormatters();
  const me = useMyMembershipId();
  const pick = usePick();
  const { amount_change: change } = trip;
  if (!change) return null;
  // Without a policy that has the city there is no amount that was replaced.
  const what = change.amount !== null ? (change.paid_outside_run ? 'both' : trip.working ? 'typed' : 'typedOnly') : 'outside';
  const date = dates.instant(change.at);
  const mine = me !== null && change.by_membership_id === me;
  return (
    <InlineMessage tone="info">
      <p>{t(`change.${what}`)}</p>
      <p>{mine ? t('change.byYou', { date }) : change.by ? t('change.by', { date, name: pick(change.by.full_name_ar, change.by.full_name_en) }) : t('change.at', { date })}</p>
      <p className="break-words">{t('change.note', { note: change.note })}</p>
    </InlineMessage>
  );
}

/** Who cancelled an approved one, when and why. */
export function TripWithdrawalNote({ trip }: { trip: Trip }) {
  const { t } = useTripsTranslation();
  const dates = useDateFormatters();
  const me = useMyMembershipId();
  const pick = usePick();
  const { withdrawal } = trip;
  if (!withdrawal) return null;
  const date = dates.instant(withdrawal.at);
  const mine = me !== null && withdrawal.by_membership_id === me;
  return (
    <>
      <p>
        {mine
          ? t('withdrawn.byYou', { date })
          : withdrawal.by
            ? t('withdrawn.by', { date, name: pick(withdrawal.by.full_name_ar, withdrawal.by.full_name_en) })
            : t('withdrawn.at', { date })}
      </p>
      <p className="break-words">{t('withdrawn.reason', { reason: withdrawal.reason })}</p>
    </>
  );
}

/** Cancels an APPROVED trip: what that changes, then the reason. */
export function WithdrawTripDialog({
  trip,
  own,
  onClose,
  onWithdrawn,
}: {
  trip: Trip;
  own: boolean;
  /** `stale`: the answer shows that what is on the screen behind is out of date. */
  onClose: (stale: boolean) => void;
  onWithdrawn: (trip: Trip) => void;
}) {
  const { t } = useTripsTranslation();
  const client = useApiClient();
  const days = useTripDays();
  const [reason, setReason] = useState('');
  const [wrong, setWrong] = useState(false);
  const [refused, setRefused] = useState<WithdrawRefusal | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    setFailure(null);
    setWrong(!fits(reason));
    if (!fits(reason)) return true;
    setSaving(true);
    const outcome = await callApi(() => tripsApi.withdraw(client, trip.id, reason.trim()));
    setSaving(false);
    if (outcome.ok) {
      onWithdrawn(outcome.data);
      return false;
    }
    const { details } = outcome.failure;
    if (details.some(({ field }) => field === 'reason')) {
      setWrong(true);
      return true;
    }
    const code = WITHDRAW_REFUSED.find((known) => details.some((detail) => detail.code === known));
    if (code) setRefused(code);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('withdraw.title')}
      description={`${trip.city.name} · ${days(trip)}`}
      saving={saving}
      failure={failure}
      hasErrors={wrong}
      onClose={() => onClose(refused !== null)}
      onSubmit={submit}
      submitLabel={t('withdraw.confirm')}
      submitVariant="destructive"
      dismissLabel={t(refused ? 'withdraw.close' : 'withdraw.keep')}
      hideSubmit={refused !== null}
    >
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(`withdraw.refused.${refused}`)}
        </InlineMessage>
      ) : (
        <>
          <InlineMessage tone="warning">
            <p>{t('withdraw.effect')}</p>
            {own ? null : <p className="mt-1">{t('withdraw.told')}</p>}
          </InlineMessage>
          <Field label={t('withdraw.reason')} required hint={t(own ? 'form.textHint' : 'withdraw.reasonHint', TEXT)} error={wrong ? t('form.textHint', TEXT) : undefined}>
            {(control) => (
              <Input
                {...control}
                name="reason"
                autoComplete="off"
                value={reason}
                onChange={(event) => {
                  setReason(event.target.value);
                  setWrong(false);
                }}
              />
            )}
          </Field>
        </>
      )}
    </FormDialog>
  );
}
