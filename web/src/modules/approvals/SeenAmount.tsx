import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, type LoadState, useApiLoad } from '@/lib/apiResult';
import { formatSar } from '@/modules/payroll/payrollModel';
import { TICKET_TYPE_CODE } from '@/modules/tickets/ticketTypes';
import { ticketsApi } from '@/modules/tickets/ticketsApi';
import { TRIP_TYPE_CODE } from '@/modules/trips/tripTypes';
import { tripsApi } from '@/modules/trips/tripsApi';
import type { ApprovalRequest } from './approvalsTypes';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/** What the record says it pays, as it is read when somebody is about to approve it. */
interface Seen {
  kind: 'trip' | 'ticket';
  /** false: he may not see it. */
  shown: boolean;
  amount: number | null;
  /** The note of whoever typed it. */
  typed: string | null;
  /** The policy gives an amount too: the typed one stands in its place. */
  policy: boolean;
  outside: boolean;
}

const NOTHING: ClientResult<null> = { data: null, response: new Response() };

/**
 * The approval of a business trip or of flight tickets says which amount the approver saw (T-0270): the server refuses it when that is no
 * longer the amount. So the dialog reads it, shows it, and sends just what it shows. `approves`: nothing is read for another decision.
 */
export function useSeenAmount(request: ApprovalRequest, approves: boolean) {
  const client = useApiClient();
  const { request_type_code: type, entity_ref: id } = request;
  const kind = type === TRIP_TYPE_CODE ? 'trip' : type === TICKET_TYPE_CODE ? 'ticket' : null;
  const on = approves && kind !== null && id !== null;
  const load = useApiLoad<Seen | null>(async () => {
    if (!on || !id) return NOTHING;
    if (kind === 'trip') {
      const { data, ...rest } = await tripsApi.get(client, id);
      const change = data?.amount_change;
      return { ...rest, data: data && { kind, shown: data.amounts_shown, amount: data.amount, typed: change && change.amount !== null ? change.note : null, policy: data.working !== null, outside: change?.paid_outside_run === true } };
    }
    const { data, ...rest } = await ticketsApi.get(client, id);
    return { ...rest, data: data && { kind: 'ticket', shown: data.amounts_shown, amount: data.amount, typed: null, policy: true, outside: false } };
  }, [client, id, kind, on]);
  const { state } = load;
  const seen = on && state.status === 'ready' ? state.data : null;
  /** He may not read it, or not its amount: he decides without one, and the server says whether that is enough. */
  const hidden = on && ((seen !== null && !seen.shown) || (state.status === 'failed' && (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND')));
  return {
    on,
    state,
    seen,
    hidden,
    reload: load.reload,
    /** Nothing can be approved yet. */
    waits: on && !hidden && seen === null,
    body: seen?.shown ? { seen_amount: seen.amount } : {},
  };
}

export function SeenAmount({ of }: { of: { on: boolean; state: LoadState<Seen | null>; seen: Seen | null; hidden: boolean; reload: () => void } }) {
  const { t } = useApprovalsTranslation();
  const { on, state, seen, hidden, reload } = of;
  if (!on) return null;
  if (hidden) return <p className="text-sm text-muted-foreground">{t('decide.seen.hidden')}</p>;
  if (state.status === 'failed')
    return (
      <InlineMessage tone="warning" role="alert">
        <p>{t('decide.seen.failed')}</p>
        <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={reload}>
          {t('remind.refresh')}
        </Button>
      </InlineMessage>
    );
  if (!seen) return <p role="status" className="text-sm text-muted-foreground">{t('decide.seen.reading')}</p>;
  return (
    <div role="status" className="rounded-card border border-border bg-muted px-4 py-3 text-sm">
      {seen.amount === null ? (
        <p>{t(seen.kind === 'trip' ? (seen.outside ? 'decide.seen.none' : 'decide.seen.noneTrip') : 'decide.seen.noneTicket')}</p>
      ) : (
        <p className="font-medium">
          {t('decide.seen.amount')}{' '}
          <span className="whitespace-nowrap tabular-nums">
            <bdi dir="ltr">{formatSar(seen.amount)}</bdi> {t('decide.seen.sar')}
          </span>
        </p>
      )}
      {seen.typed !== null ? <p className="break-words">{t(seen.policy ? 'decide.seen.typed' : 'decide.seen.typedOnly', { note: seen.typed })}</p> : null}
      {seen.outside ? <p>{t('decide.seen.outside')}</p> : null}
    </div>
  );
}
