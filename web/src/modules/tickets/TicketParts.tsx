import { BanIcon, CheckIcon, ClockIcon, HourglassIcon, Undo2Icon, XIcon } from 'lucide-react';
import { type ComponentProps, type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FormDialog, useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { nationalityName } from '@/modules/people/nationalities';
import { useMonthLabel } from '@/modules/time/timeUi';
import { TICKETS_PATHS } from './paths';
import { TEXT, WITHDRAW_REFUSED, type WithdrawRefusal, fits } from './ticketModel';
import type { Ticket, TicketProblem, TicketStatus, TicketTerms } from './ticketTypes';
import { ticketsApi } from './ticketsApi';
import { useTicketsTranslation } from './useTicketsTranslation';

const LOOK: Record<TicketStatus, Pick<ComponentProps<typeof Badge>, 'tone' | 'icon'>> = {
  PENDING: { tone: 'warning', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CheckIcon },
  REJECTED: { tone: 'danger', icon: XIcon },
  CANCELLED: { tone: 'muted', icon: BanIcon },
  WITHDRAWN: { tone: 'muted', icon: Undo2Icon },
};

/** Icon shape + words, never colour alone. */
export function TicketStatusBadge({ status }: { status: TicketStatus }) {
  const { t } = useTicketsTranslation();
  return <Badge {...LOOK[status]}>{t(`status.${status}`)}</Badge>;
}

export function Sar({ halalas }: { halalas: number }) {
  const { t } = useTicketsTranslation();
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{formatSar(halalas)}</bdi> {t('sar')}
    </span>
  );
}

/** How many tickets, and for whom they are. */
export function TicketCount({ tickets, family }: { tickets: number | null; family: number | null }) {
  const { t } = useTicketsTranslation();
  if (tickets === null) return null;
  return (
    <>
      <span className="tabular-nums">{tickets}</span>
      {family === null ? null : <span className="block text-xs text-muted-foreground">{family > 0 ? t('count.family', { n: family }) : t('count.own')}</span>}
    </>
  );
}

/** What the tickets pay, and how far that is: never a number of our own. */
export function TicketAmount({ ticket }: { ticket: Ticket }) {
  const { t } = useTicketsTranslation();
  const month = useMonthLabel();
  if (ticket.status !== 'PENDING' && ticket.status !== 'APPROVED' && ticket.status !== 'WITHDRAWN') return <>—</>;
  if (!ticket.amounts_shown) return <span className="text-muted-foreground">{t('amount.hidden')}</span>;
  if (ticket.amount === null) return <span className="text-muted-foreground">{t(ticket.status === 'PENDING' ? 'amount.later' : 'amount.none')}</span>;
  const more =
    ticket.status === 'PENDING'
      ? t('amount.expected')
      : ticket.amount === 0
        ? null
        : ticket.status === 'WITHDRAWN'
          ? t('amount.withdrawn')
          : ticket.payment
            ? t(`amount.way.${ticket.payment.way}`, { month: month(ticket.payment.month) })
            : t(ticket.in_settlement ? 'amount.inSettlement' : 'amount.noRun');
  return (
    <>
      <Sar halalas={ticket.amount} />
      {more ? <span className="block text-xs text-muted-foreground">{more}</span> : null}
    </>
  );
}

/** Whether a ticket of this year was paid to him before, as the locked runs say it. */
export function usePaidBefore() {
  const { t } = useTicketsTranslation();
  const month = useMonthLabel();
  return (paidIn: string | null) => (paidIn ? t('paid.in', { month: month(paidIn) }) : t('paid.none'));
}

/** Facts of a request with their names. */
export function Facts({ items }: { items: ReadonlyArray<{ label: string; value: ReactNode }> }) {
  return (
    <dl className="grid grid-cols-2 gap-x-6 gap-y-2 sm:grid-cols-3">
      {items.map(({ label, value }) => (
        <div key={label}>
          <dt className="text-xs text-muted-foreground">{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** What the amount comes from: the cost of one ticket in the policy and for how many. */
export function TicketTermsList({ terms, waiting }: { terms: TicketTerms; waiting: boolean }) {
  const { t, i18n } = useTicketsTranslation();
  return (
    <section aria-label={t('terms.title')} className="flex flex-col gap-2 rounded-card border border-border bg-muted px-4 py-3 text-sm">
      <p className="font-medium">{t('terms.title')}</p>
      <Facts
        items={[
          { label: t('terms.nationality'), value: nationalityName(terms.nationality, i18n.language.startsWith('en') ? 'en' : 'ar') },
          { label: t('terms.cost'), value: <Sar halalas={terms.cost} /> },
          { label: t('terms.tickets'), value: <span className="tabular-nums">{terms.tickets}</span> },
        ]}
      />
      <p className="text-xs text-muted-foreground">{t(waiting ? 'terms.noteNow' : 'terms.noteThen')}</p>
    </section>
  );
}

/** To the ticket policy, for who may change it. */
export function PolicyLink() {
  const { t } = useTicketsTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.payrollComponentManage)) return null;
  return (
    <Link href={TICKETS_PATHS.policy} className="font-medium underline underline-offset-4">
      {t('toPolicy')}
    </Link>
  );
}

/** Why the last approval of a waiting request is refused today: what is missing, that nothing happens to the request, and who can do what. */
export function TicketBlocked({ problem }: { problem: TicketProblem }) {
  const { t } = useTicketsTranslation();
  return (
    <InlineMessage tone="warning">
      <p className="flex items-center gap-2 font-medium">
        <HourglassIcon className="size-4 shrink-0" aria-hidden="true" />
        {t('blocked.title')}
      </p>
      <p className="mt-1">{t(`blocked.why.${problem}`)}</p>
      <p className="mt-2">{t('blocked.stays')}</p>
      <dl className="mt-2 flex flex-col gap-1">
        {(['approver', 'requester', 'policy'] as const).map((who) => (
          <div key={who} className="flex flex-wrap gap-x-1">
            <dt className="font-medium">{t(`blocked.who.${who}`)}</dt>
            <dd>
              {t(who === 'approver' ? 'blocked.can.approver' : `blocked.can.${who}.${problem}`)} {who === 'policy' ? <PolicyLink /> : null}
            </dd>
          </div>
        ))}
      </dl>
    </InlineMessage>
  );
}

/** Who cancelled an approved one, when and why. */
export function TicketWithdrawalNote({ ticket }: { ticket: Ticket }) {
  const { t } = useTicketsTranslation();
  const dates = useDateFormatters();
  const me = useMyMembershipId();
  const pick = usePick();
  const { withdrawal } = ticket;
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

/** Cancels an APPROVED request: what that changes, then the reason. */
export function WithdrawTicketDialog({
  ticket,
  own,
  onClose,
  onWithdrawn,
}: {
  ticket: Ticket;
  own: boolean;
  /** `stale`: the answer shows that what is on the screen behind is out of date. */
  onClose: (stale: boolean) => void;
  onWithdrawn: (ticket: Ticket) => void;
}) {
  const { t } = useTicketsTranslation();
  const client = useApiClient();
  const pick = usePick();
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
    const outcome = await callApi(() => ticketsApi.withdraw(client, ticket.id, reason.trim()));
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
      description={own ? t('withdraw.of', { year: ticket.year }) : t('withdraw.ofStaff', { year: ticket.year, name: pick(ticket.employee.full_name_ar, ticket.employee.full_name_en) })}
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
