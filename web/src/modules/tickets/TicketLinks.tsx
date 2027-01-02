import { Link } from '@/app/router';
import { Button, buttonVariants } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useMyEmployee } from '@/modules/time/timeUi';
import { TICKETS_PATHS } from './paths';
import { ticketsApi } from './ticketsApi';
import { useTicketsTranslation } from './useTicketsTranslation';
import { mayOpenTicketPolicy, mayOpenTickets } from './ways';

const linkClasses = cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11');

/**
 * Over the reader's own requests, beside the trips (T-0297). His tickets, when he has any: those somebody else asked for on his behalf are
 * not among the requests he sent. Those of the employees, for who may open them and not the ticket policy, where the button to them stands.
 */
export function TicketLinks() {
  const { t } = useTicketsTranslation();
  const { can } = usePermissions();
  const staff = mayOpenTickets(can) && !mayOpenTicketPolicy(can);
  return (
    <>
      {can(PERMISSION.ticketRead) ? <MyTicketsLink /> : null}
      {staff ? (
        <Link href={TICKETS_PATHS.manage} className={linkClasses}>
          {t('links.staff')}
        </Link>
      ) : null}
    </>
  );
}

const NOBODY: ClientResult<null> = { data: null, response: new Response() };

function MyTicketsLink() {
  const { t } = useTicketsTranslation();
  const client = useApiClient();
  const me = useMyEmployee();
  const id = me.state.status === 'ready' ? me.state.data.employee_id : null;
  // Always with his own number: without one, who reads the whole company is answered with the tickets of everybody.
  const { state, reload } = useApiLoad(() => (id ? ticketsApi.list(client, { employee_id: id, limit: 1 }) : Promise.resolve(NOBODY)), [client, id]);
  const failed = me.state.status === 'failed' ? { failure: me.state.failure, again: me.reload } : me.state.status === 'ready' && state.status === 'failed' ? { failure: state.failure, again: reload } : null;

  // Refused: he has no tickets to see here. Anything else may hide some from him, so it is said.
  if (failed && failed.failure.kind !== 'denied')
    return (
      <InlineMessage tone="warning" role="status" className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <span>{t('links.failed')}</span>
        <Button type="button" size="sm" variant="outline" className="text-foreground max-md:h-11" aria-label={t('links.again')} onClick={failed.again}>
          {t('retry')}
        </Button>
      </InlineMessage>
    );
  if (state.status !== 'ready' || !state.data || state.data.items.length === 0) return null;
  return (
    <Link href={TICKETS_PATHS.mine} className={linkClasses}>
      {t('mine.title')}
    </Link>
  );
}
