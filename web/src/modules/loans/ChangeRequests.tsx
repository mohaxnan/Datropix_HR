import { CircleAlertIcon, CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, HandCoinsIcon, type LucideIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import type { LoadState } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useMonthLabel } from './loansUi';
import type { LoanChangeRequest, LoanChangeRequestList, LoanChangeStatus } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

const LOOK: Record<LoanChangeStatus, { tone: 'info' | 'warning' | 'success' | 'danger' | 'muted'; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'warning', icon: HandCoinsIcon },
  APPLIED: { tone: 'success', icon: CircleCheckIcon },
  NOT_APPLIED: { tone: 'danger', icon: CircleAlertIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** Why an approved change was not applied (`outcome_code`); another code gets a general sentence. */
const OUTCOMES: readonly string[] = [
  'CONSENT_REQUIRED',
  'IN_PAYROLL',
  'POSTPONE_LIMIT',
  'AFTER_EXIT',
  'NOT_REPAYING',
  'LOCKED_MONTH',
  'MONTH_CLOSED',
  'IN_THE_PAST',
  'NOT_OPEN',
  'NOTHING_TO_RESCHEDULE',
  'PAYROLL_BUSY',
  'PAID_MEANWHILE',
  'NOT_PAID',
  'WITHDRAWN',
];

/** An approved early payment that somebody ended without a payment: it is over, nothing went wrong. */
const ENDED: readonly string[] = ['NOT_PAID', 'WITHDRAWN'];

/** What was asked for, in one sentence. */
function useWhat() {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  return (request: LoanChangeRequest): string => {
    if (request.kind === 'POSTPONE') {
      const seqs = [...request.installment_seqs].sort((a, b) => a - b);
      return t('change.what.POSTPONE', { count: seqs.length, seqs: seqs.join(t('common.listSeparator')) });
    }
    if (request.kind === 'RESCHEDULE') {
      const month = request.from_month ? monthLabel(request.from_month) : '—';
      return request.monthly_amount !== null
        ? t('change.what.RESCHEDULE_AMOUNT', { amount: formatSar(request.monthly_amount), month })
        : t('change.what.RESCHEDULE', { count: request.installment_count ?? 0, month });
    }
    const what = request.amount === null ? t('change.what.SETTLE_ALL') : t('change.what.SETTLE_PART', { amount: formatSar(request.amount) });
    const effect = request.amount !== null && request.effect ? t(`settle.effect.${request.effect}`) : null;
    const day = request.intended_on ? t('change.intended', { date: dates.civil(request.intended_on) }) : null;
    return [what, effect, day].filter(Boolean).join(' · ');
  };
}

function ChangeRequestItem({
  request,
  own,
  onRecord,
  onEnd,
}: {
  request: LoanChangeRequest;
  own: boolean;
  onRecord: ((request: LoanChangeRequest) => void) | null;
  onEnd: ((request: LoanChangeRequest) => void) | null;
}) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const what = useWhat();
  const ended = request.status === 'NOT_APPLIED' && ENDED.includes(request.outcome_code ?? '');
  const look = ended ? LOOK.CANCELLED : (LOOK[request.status] ?? LOOK.PENDING);
  // Only an early payment stays APPROVED: the other changes are applied with the decision.
  const waiting = request.status === 'APPROVED' && request.kind === 'SETTLE';
  return (
    <li className="flex flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="font-medium">{what(request)}</span>
        <Badge tone={look.tone} icon={look.icon}>
          {t(`change.status.${ended ? request.outcome_code : request.status}`)}
        </Badge>
      </div>
      <p className="text-xs text-muted-foreground">
        {t('change.sentAt', { date: dates.instant(request.created_at) })}
        {request.decided_at && request.status !== 'CANCELLED' ? <> · {t('change.decidedAt', { date: dates.instant(request.decided_at) })}</> : null}
        {request.closed_at ? <> · {t('change.endedAt', { date: dates.instant(request.closed_at) })}</> : null}
      </p>
      {request.reason ? <p>{t('change.because', { reason: request.reason })}</p> : null}
      {request.status === 'NOT_APPLIED' ? (
        <p>{t(`change.outcome.${OUTCOMES.includes(request.outcome_code ?? '') ? request.outcome_code : 'OTHER'}`)}</p>
      ) : null}
      {request.close_reason ? <p>{t('change.endReason', { reason: request.close_reason })}</p> : null}
      {waiting ? <p>{t(own ? 'change.waiting.own' : 'change.waiting.staff')}</p> : null}
      <div className="flex flex-wrap items-center gap-3">
        {waiting && onRecord ? (
          <Button type="button" size="sm" onClick={() => onRecord(request)}>
            {t('settle.confirm')}
          </Button>
        ) : null}
        {waiting && onEnd ? (
          <Button type="button" size="sm" variant="outline" onClick={() => onEnd(request)}>
            {t(own ? 'withdraw.open' : 'closeRequest.open')}
          </Button>
        ) : null}
        {own && request.approval_request_id ? (
          <Link href={`/requests/${request.approval_request_id}`} className="text-primary underline-offset-4 hover:underline">
            {t('change.open')}
          </Link>
        ) : null}
      </div>
    </li>
  );
}

/** The change requests of one loan with their state, newest first (as the server orders them). */
export function ChangeRequests({
  state,
  own,
  onRetry,
  onRecord,
  onEnd,
}: {
  state: LoadState<LoanChangeRequestList>;
  own: boolean;
  onRetry: () => void;
  /** Records the early payment of an approved request; null when this person may not. */
  onRecord: ((request: LoanChangeRequest) => void) | null;
  /** Ends an approved early payment nobody paid: HR closes it, the employee withdraws it; null when this person may not. */
  onEnd: ((request: LoanChangeRequest) => void) | null;
}) {
  const { t } = useLoansTranslation();
  if (state.status === 'ready' && state.data.items.length === 0 && !own) return null;
  return (
    <section aria-labelledby="loan-changes" className="mb-6">
      <h2 id="loan-changes" className="mb-2 text-base font-semibold">
        {t('change.section')}
      </h2>
      {state.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : state.status === 'failed' ? (
        <>
          {onRecord ? <p className="mb-2 text-sm">{t('settle.unread')}</p> : null}
          <ApiFailureState failure={state.failure} onRetry={onRetry} />
        </>
      ) : state.data.items.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('change.none')}</p>
      ) : (
        <ul className="flex flex-col gap-3">
          {state.data.items.map((request) => (
            <ChangeRequestItem key={request.id} request={request} own={own} onRecord={onRecord} onEnd={onEnd} />
          ))}
        </ul>
      )}
    </section>
  );
}
