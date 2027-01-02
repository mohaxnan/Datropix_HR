import { PlaneIcon, PlusIcon, SearchIcon, UsersIcon } from 'lucide-react';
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
import { TicketAmount, TicketCount, TicketStatusBadge, TicketWithdrawalNote, WithdrawTicketDialog } from './TicketParts';
import { TicketRequestDialog } from './TicketRequestDialog';
import { TICKETS_PATHS } from './paths';
import { TICKET_STATUSES } from './ticketModel';
import type { Ticket, TicketStatus } from './ticketTypes';
import { type TicketQuery, ticketsApi } from './ticketsApi';
import { useTicketsTranslation } from './useTicketsTranslation';
import { mayOpenTicketPolicy } from './ways';

const useTickets = (query: Omit<TicketQuery, 'cursor'>) => {
  const client = useApiClient();
  const { employee_id, status, q } = query;
  return usePaged((cursor) => ticketsApi.list(client, { employee_id, status, q, cursor }), [client, employee_id, status, q]);
};

/** `/tickets/mine`: the reader's own flight tickets, and asking for one (`?ask=1` opens the form). */
export function MyTicketsPage() {
  const { t } = useTicketsTranslation();
  const me = useMyEmployee();
  if (me.state.status === 'loading') return <LoadingState lines={5} />;
  if (me.state.status === 'failed') return <ApiFailureState failure={me.state.failure} onRetry={me.reload} />;
  const id = me.state.data.employee_id;
  if (id) return <MyTickets employeeId={id} />;
  return (
    <>
      <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} />
      <InlineMessage tone="info">{t('mine.notLinked')}</InlineMessage>
    </>
  );
}

function MyTickets({ employeeId }: { employeeId: string }) {
  const { t } = useTicketsTranslation();
  const list = useTickets({ employee_id: employeeId });
  const ask = new URLSearchParams(useLocationSearch()).get('ask') === '1';
  const [notice, setNotice] = useState<string | null>(null);
  const may = list.state.status === 'ready' && list.state.data.may_request;
  const open = (asking: boolean) => navigate(asking ? TICKETS_PATHS.ask : TICKETS_PATHS.mine, { replace: true });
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
      <Tickets list={list} myId={employeeId} withEmployee={false} empty={{ title: t('mine.emptyTitle'), text: t(may ? 'mine.empty' : 'mine.emptyRead') }} onNotice={setNotice} />
      {ask && may ? (
        <TicketRequestDialog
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

type Filter = TicketStatus | 'ALL';

/** `/tickets/manage`: the flight tickets of the employees, and asking for one of them (`?for=` opens the form for him). */
export function TicketsPage() {
  const { t } = useTicketsTranslation();
  const { can } = usePermissions();
  const mayPolicy = mayOpenTicketPolicy(can);
  const mayFile = can(PERMISSION.ticketRequestOnBehalf);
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
  // Without a chosen employee the server answers who reads only his team, or some employees, with his own tickets: he chooses first.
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
            {mayPolicy ? (
              <Link href={TICKETS_PATHS.policy} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')}>
                {t('manage.policy')}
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
      <ForChosenEmployee path={TICKETS_PATHS.manage} allowed={mayFile}>
        {(one, clear) => <TicketRequestDialog onBehalf employee={one} onDoubt={again} onClose={clear} onSubmitted={sent(clear)} />}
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
          <FilterTabs label={t('manage.filter')} tabs={(['ALL', ...TICKET_STATUSES] as const).map((key) => ({ key, label: key === 'ALL' ? t('manage.all') : t(`status.${key}`) }))} value={filter} onChange={setFilter} />
          <StaffTickets key={round} query={{ employee_id: employee || undefined, status: filter === 'ALL' ? undefined : filter, q: q || undefined }} myId={myId} onNotice={setNotice} />
        </>
      )}
      {asking ? <TicketRequestDialog onBehalf onDoubt={again} onClose={() => setAsking(false)} onSubmitted={sent(() => setAsking(false))} /> : null}
    </>
  );
}

function StaffTickets({ query, myId, onNotice }: { query: Omit<TicketQuery, 'cursor'>; myId: string | null; onNotice: (text: string) => void }) {
  const { t } = useTicketsTranslation();
  const list = useTickets(query);
  const filtered = Object.values(query).some(Boolean);
  return (
    <>
      {list.state.status === 'ready' && list.items.length > 0 ? (
        <p role="status" className="mb-2 text-sm text-muted-foreground">
          {t('manage.total', { n: list.state.data.total })}
        </p>
      ) : null}
      <Tickets list={list} myId={myId} withEmployee empty={{ title: t(filtered ? 'manage.emptyFiltered' : 'manage.emptyTitle'), text: t(filtered ? 'manage.emptyFilteredHint' : 'manage.empty') }} onNotice={onNotice} />
    </>
  );
}

/** The rows with what the reader may do to each. */
function Tickets({
  list,
  myId,
  withEmployee,
  empty,
  onNotice,
}: {
  list: ReturnType<typeof useTickets>;
  myId: string | null;
  withEmployee: boolean;
  empty: { title: string; text: string };
  onNotice: (text: string) => void;
}) {
  const { t } = useTicketsTranslation();
  const [withdrawing, setWithdrawing] = useState<Ticket | null>(null);
  const [cancelling, setCancelling] = useState<Ticket | null>(null);
  const replace = (ticket: Ticket) => list.update((items) => items.map((item) => (item.id === ticket.id ? ticket : item)));

  if (list.state.status === 'loading') return <LoadingState lines={5} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  if (list.items.length === 0) return <EmptyState icon={PlaneIcon} title={empty.title} description={empty.text} />;
  return (
    <>
      <TicketsTable tickets={list.items} withEmployee={withEmployee} onWithdraw={setWithdrawing} onCancel={setCancelling} />
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      {withdrawing ? (
        <WithdrawTicketDialog
          ticket={withdrawing}
          own={withdrawing.employee.id === myId}
          onClose={(stale) => {
            setWithdrawing(null);
            if (stale) list.reload();
          }}
          onWithdrawn={(ticket) => {
            setWithdrawing(null);
            replace(ticket);
            onNotice(t('withdraw.done'));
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
            // The record follows its request a moment later (worker), so the row is changed here.
            replace({ ...cancelling, status: 'CANCELLED', problem: null });
            setCancelling(null);
            onNotice(t('cancelled'));
          }}
        />
      ) : null}
    </>
  );
}

function TicketsTable({ tickets, withEmployee, onWithdraw, onCancel }: { tickets: readonly Ticket[]; withEmployee: boolean; onWithdraw: (ticket: Ticket) => void; onCancel: (ticket: Ticket) => void }) {
  const { t } = useTicketsTranslation();
  const pick = usePick();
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
            {(['year', 'tickets', 'status', 'amount'] as const).map((key) => (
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
          {tickets.map((ticket) => {
            const person = pick(ticket.employee.full_name_ar, ticket.employee.full_name_en);
            const which = { year: ticket.year, name: person };
            const of = (key: string) => t(`${key}${withEmployee ? 'Staff' : ''}`, which);
            const request = ticket.approval_request_id;
            return (
              <tr key={ticket.id} className="border-t border-border">
                {withEmployee ? (
                  <th scope="row" className={thClasses}>
                    {person}
                    <span className="block text-xs text-muted-foreground">
                      <bdi dir="ltr" className="font-mono">
                        {ticket.employee.employee_code}
                      </bdi>
                    </span>
                  </th>
                ) : null}
                <td data-label={t('col.year')} className={tdClasses}>
                  {request ? (
                    <Link href={APPROVALS_PATHS.request(request)} className="font-medium text-primary underline-offset-4 hover:underline" aria-label={of('row.open')}>
                      {ticket.year}
                    </Link>
                  ) : (
                    <span className="font-medium">{ticket.year}</span>
                  )}
                </td>
                <td data-label={t('col.tickets')} className={tdClasses}>
                  <TicketCount tickets={ticket.tickets} family={ticket.family_members} />
                </td>
                <td data-label={t('col.status')} className={tdClasses}>
                  <TicketStatusBadge status={ticket.status} />
                  {ticket.problem && ticket.status === 'PENDING' ? <span className="mt-1 block max-w-xs text-xs text-muted-foreground">{t(`row.problem.${ticket.problem}`)}</span> : null}
                  {ticket.problem && ticket.status === 'APPROVED' ? <span className="mt-1 block max-w-xs text-xs text-muted-foreground">{t('row.policyMoved')}</span> : null}
                  {ticket.withdrawal ? (
                    <div className="mt-1 max-w-xs text-xs text-muted-foreground">
                      <TicketWithdrawalNote ticket={ticket} />
                    </div>
                  ) : null}
                </td>
                <td data-label={t('col.amount')} className={tdClasses}>
                  <TicketAmount ticket={ticket} />
                </td>
                <td className={tdClasses}>
                  {ticket.status === 'PENDING' && request && me !== null && ticket.requested_by_membership_id === me ? (
                    <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-label={of('row.cancelOf')} onClick={() => onCancel(ticket)}>
                      {t('row.cancel')}
                    </Button>
                  ) : null}
                  {ticket.may_withdraw ? (
                    <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-label={of('row.withdrawOf')} onClick={() => onWithdraw(ticket)}>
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
