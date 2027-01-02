import { type ReactNode, useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { NotSet, Notice } from '@/modules/approvals/approvalsUi';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { useMyEmployee } from '@/modules/time/timeUi';
import { TicketAmount, TicketBlocked, TicketCount, TicketStatusBadge, TicketTermsList, TicketWithdrawalNote, WithdrawTicketDialog, usePaidBefore } from './TicketParts';
import { readTicketFacts } from './ticketModel';
import type { Ticket } from './ticketTypes';
import { ticketsApi } from './ticketsApi';
import { useTicketsTranslation } from './useTicketsTranslation';

const NO_RECORD: ClientResult<null> = { data: null, response: new Response() };

/**
 * Request detail of the flight tickets of a year (T-0297): for whom and how many, since when he works here, whether a ticket of the year
 * was paid, and what these pay. No waiting time is checked by the system, so who decides sees the facts. They also stand in the request
 * itself, for when the record cannot be read.
 */
export function TicketApprovalDetails({ request, employeeName }: { request: ApprovalRequest; employeeName: string }) {
  const { t } = useTicketsTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const paid = usePaidBefore();
  const me = useMyEmployee();
  const headingId = useId();
  const [withdrawing, setWithdrawing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const id = request.entity_ref;
  // A decision changes the tickets too, so they are read again with the state of the request.
  const record = useApiLoad<Ticket | null>(() => (id ? ticketsApi.get(client, id) : Promise.resolve(NO_RECORD)), [client, id, request.status]);
  const ticket = record.state.status === 'ready' ? record.state.data : null;
  const facts = readTicketFacts(request.facts);
  // The decision reaches the record a moment later: until then its old state would contradict the request.
  const applying = ticket?.status === 'PENDING' && (request.status === 'APPROVED' || request.status === 'REJECTED' || request.status === 'CANCELLED');
  const waits = request.status === 'IN_APPROVAL' || request.status === 'RETURNED';

  const year = ticket?.year ?? facts.year;
  const hired = ticket?.hire_date ?? facts.hire_date;
  const tickets = ticket?.tickets ?? facts.tickets;
  // The month is hidden with the amounts, and null then does not mean "none": the request itself still says yes or no.
  const before = ticket?.amounts_shown ? paid(ticket.paid_in_month) : facts.paid === null ? null : t(facts.paid ? 'paid.yesThen' : 'paid.noThen');
  const items: Array<{ label: string; value: ReactNode }> = [
    { label: t('col.employee'), value: employeeName },
    { label: t('col.year'), value: year === null ? null : <span className="tabular-nums">{year}</span> },
    { label: t('col.tickets'), value: tickets === null ? null : <TicketCount tickets={tickets} family={ticket?.family_members ?? facts.family_members} /> },
    { label: t('fact.hired'), value: hired ? dates.civil(hired) : null },
    ...(ticket ? [{ label: t('fact.monthsThen'), value: <span className="tabular-nums">{ticket.service_months}</span> }] : []),
    ...(year !== null && before !== null ? [{ label: t('fact.paid', { year }), value: before }] : []),
    ...(ticket && !applying
      ? [
          { label: t('col.status'), value: <TicketStatusBadge status={ticket.status} /> },
          { label: t('col.amount'), value: <TicketAmount ticket={ticket} /> },
        ]
      : []),
  ];

  return (
    <section aria-labelledby={headingId} className="mb-6 flex flex-col gap-4 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="text-base font-semibold">
        {t('detail.title')}
      </h2>
      <Notice text={notice} />
      {ticket?.withdrawal ? (
        <InlineMessage tone="warning">
          <TicketWithdrawalNote ticket={ticket} />
        </InlineMessage>
      ) : null}
      {ticket?.problem && waits && ticket.status === 'PENDING' ? <TicketBlocked problem={ticket.problem} /> : null}
      {ticket?.problem && ticket.status === 'APPROVED' ? <InlineMessage tone="warning">{t('detail.moved')}</InlineMessage> : null}
      <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2">
        {items.map(({ label, value }) => (
          <div key={label} className="flex flex-col gap-1">
            <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
            <dd className="text-sm">{value ?? <NotSet />}</dd>
          </div>
        ))}
      </dl>
      {waits ? <p className="text-xs text-muted-foreground">{t('detail.noWait')}</p> : null}
      {ticket?.terms && !applying ? <TicketTermsList terms={ticket.terms} waiting={ticket.status === 'PENDING'} /> : null}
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
      {waits ? <p className="text-xs text-muted-foreground">{t('detail.effect')}</p> : null}
      {ticket?.may_withdraw ? (
        <Button type="button" size="sm" variant="outline" className="self-start max-sm:h-11" onClick={() => setWithdrawing(true)}>
          {t('row.withdraw')}
        </Button>
      ) : null}
      {withdrawing && ticket ? (
        <WithdrawTicketDialog
          ticket={ticket}
          own={me.state.status === 'ready' && me.state.data.employee_id === ticket.employee.id}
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
