import { BanIcon, CheckIcon, ClockIcon, HourglassIcon, Undo2Icon, XIcon } from 'lucide-react';
import { type ComponentProps, useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FormDialog, useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { ALLOWANCES, FIELD_OF, TEXT, WITHDRAW_REFUSED, type WithdrawRefusal, fits } from './tripModel';
import type { Trip, TripAllowance, TripProblem, TripStatus, TripTerms } from './tripTypes';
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
  if (trip.amount === null) return <span className="text-muted-foreground">{t(trip.status === 'PENDING' ? 'amount.later' : 'amount.none')}</span>;
  if (trip.status === 'PENDING')
    return (
      <>
        <Sar halalas={trip.amount} />
        <span className="block text-xs text-muted-foreground">{t('amount.expected')}</span>
      </>
    );
  const paid = trip.amount > 0 && trip.status === 'APPROVED';
  return (
    <>
      <Sar halalas={trip.amount} />
      {paid ? (
        <span className="block text-xs text-muted-foreground">
          {trip.payment ? t(`amount.way.${trip.payment.way}`, { month: month(trip.payment.month) }) : t(trip.in_settlement ? 'amount.inSettlement' : 'amount.noRun')}
        </span>
      ) : null}
      {trip.status === 'WITHDRAWN' && trip.amount > 0 ? <span className="block text-xs text-muted-foreground">{t('amount.withdrawn')}</span> : null}
    </>
  );
}

/** What the policy says of the city, as it is written there. */
export function TripTermsList({ terms, waiting }: { terms: TripTerms; waiting: boolean }) {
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
          <dd className="tabular-nums">{place.travel_days}</dd>
        </div>
        <div>
          <dt className="text-xs text-muted-foreground">{t('terms.basis')}</dt>
          <dd>{t(`terms.basisOf.${terms.stay_basis}`)}</dd>
        </div>
      </dl>
      <p className="text-xs text-muted-foreground">{t(waiting ? 'terms.noteNow' : 'terms.noteThen')}</p>
    </section>
  );
}

function PoliciesLink() {
  const { t } = useTripsTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.payrollComponentManage)) return null;
  return (
    <Link href={POLICIES} className="font-medium underline underline-offset-4">
      {t('blocked.toPolicies')}
    </Link>
  );
}

/** Why the last approval of a waiting trip is refused today: what is missing, that nothing happens to the request, and who can do what. */
export function TripBlocked({ problem, open }: { problem: TripProblem; open: readonly TripAllowance[] }) {
  const { t } = useTripsTranslation();
  const rule = problem === 'TRIP_AMOUNT_RULE_OPEN';
  return (
    <InlineMessage tone="warning">
      <p className="flex items-center gap-2 font-medium">
        <HourglassIcon className="size-4 shrink-0" aria-hidden="true" />
        {t('blocked.title')}
      </p>
      <p className="mt-1">{t(`blocked.why.${problem}`)}</p>
      {rule && open.length > 0 ? (
        <ul aria-label={t('blocked.open')} className="mt-1 list-disc ps-5">
          {open.map((one) => (
            <li key={one}>{t(`allowance.${one}`)}</li>
          ))}
        </ul>
      ) : null}
      <p className="mt-2">{t('blocked.stays')}</p>
      <dl className="mt-2 flex flex-col gap-1">
        {(['approver', 'requester', 'policies'] as const).map((who) => (
          <div key={who} className="flex flex-wrap gap-x-1">
            <dt className="font-medium">{t(`blocked.who.${who}`)}</dt>
            <dd>
              {t(`blocked.can.${who}.${problem}`)} {who === 'policies' && !rule ? <PoliciesLink /> : null}
            </dd>
          </div>
        ))}
      </dl>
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
