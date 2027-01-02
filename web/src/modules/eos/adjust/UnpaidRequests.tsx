import { PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, isUnsure } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { eosApi } from '../eosApi';
import type { Settlement, SettlementEntry } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { type UnpaidRequest, entriesFor, isOutside, notTaken, refusalOf, unpaidOf } from './adjustModel';

/** «Trip, days from … to …», or «Tickets of 2027». */
export function useRequestName() {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  return ({ kind, days, year }: Pick<UnpaidRequest, 'kind' | 'days' | 'year'>) =>
    kind === 'BUSINESS_TRIP' && days
      ? days.first === days.last
        ? t('adjust.requests.tripDay', { date: dates.civil(days.first) })
        : t('adjust.requests.trip', { from: dates.civil(days.first), to: dates.civil(days.last) })
      : t('adjust.requests.tickets', { year });
}

/** Which trip or tickets an addition pays. */
export function RequestOf({ entry }: { entry: Pick<SettlementEntry, 'request'> }) {
  const name = useRequestName();
  const { request } = entry;
  if (!request) return null;
  const { kind, first_day: first, last_day: last } = request;
  return <span className="block text-xs">{name({ kind, days: { first, last }, year: Number(first.slice(0, 4)) })}</span>;
}

/**
 * The approved trips and tickets that no run pays and this settlement does not either: chosen ones become additions of a draft, each with its
 * own amount. All or none of them, so a refused one is said on its own line and can be left out.
 */
export function UnpaidRequests({ settlement: s, room, onRead, onDone }: { settlement: Settlement; /** How many additions it can still have. */ room: number; onRead: (now: Settlement) => void; onDone: (now: Settlement, said: string) => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const nameOf = useRequestName();
  const all = unpaidOf(s);
  const [marked, setMarked] = useState<Readonly<Record<string, boolean>>>({});
  const [refused, setRefused] = useState<Record<string, string>>({});
  const [failed, setFailed] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // What an amount typed by hand may pay already is chosen by nobody but the reader.
  const maybePaid = {
    BUSINESS_TRIP: (s.unpaid_trips?.by_hand ?? 0) > 0 || s.warnings.includes('BUSINESS_TRIP_BY_HAND'),
    FLIGHT_TICKET: (s.unpaid_tickets?.by_hand ?? 0) > 0 || s.warnings.includes('FLIGHT_TICKET_BY_HAND'),
  };
  const isChosen = ({ kind, request_id }: UnpaidRequest) => marked[request_id] ?? !maybePaid[kind];
  const chosen = all.filter(isChosen);
  const typed = (s.unpaid_trips?.by_hand ?? 0) + (s.unpaid_tickets?.by_hand ?? 0);
  if (all.length === 0) return null;

  async function take() {
    const asked = chosen.map(({ kind, request_id }) => ({ kind, request_id }));
    setSaving(true);
    setFailed(null);
    setRefused({});
    const outcome = await callApi(() => eosApi.takeRequests(client, s.id, asked));
    const unsure = !outcome.ok && isUnsure(outcome.failure);
    // After a refusal what stands behind may be out of date; after a lost answer it tells whether they were taken.
    const read = outcome.ok ? null : await callApi(() => eosApi.get(client, s.id));
    setSaving(false);
    const now = outcome.ok ? outcome.data : unsure && read?.ok && entriesFor(read.data, asked).length === asked.length ? read.data : null;
    if (now) {
      onDone(now, entriesFor(now, asked).some(isOutside) ? 'adjust.requests.doneOutside' : 'adjust.requests.done');
      return;
    }
    if (outcome.ok) return;
    if (read?.ok) onRead(read.data);
    if (unsure) return setFailed(read?.ok ? 'adjust.requests.notSaved' : 'adjust.requests.doubt');
    const why = notTaken(outcome.failure);
    setRefused(why);
    setFailed(Object.keys(why).length > 0 ? 'adjust.requests.none' : (refusalOf(outcome.failure) ?? 'adjust.requests.notSaved'));
  }

  return (
    <section aria-label={t('adjust.requests.title')} className="flex flex-col gap-2 rounded-card border border-border bg-muted p-3 text-sm">
      <h3 className="font-semibold">{t('adjust.requests.title')}</h3>
      <p>{t('adjust.requests.hint')}</p>
      {typed > 0 ? (
        <InlineMessage tone="warning">
          {t('adjust.requests.typed')} <Money halalas={typed} unit />. {t('adjust.requests.typedNext')}
        </InlineMessage>
      ) : null}
      <ul className="divide-y divide-border">
        {all.map((one) => {
          const why = refused[one.request_id];
          return (
            <li key={one.request_id} className="py-1">
              <label className="flex min-h-(--control-height) flex-wrap items-center gap-x-3 gap-y-1 max-sm:min-h-11">
                <input
                  type="checkbox"
                  className="size-4 shrink-0 accent-primary"
                  disabled={saving}
                  checked={isChosen(one)}
                  onChange={(event) => setMarked({ ...marked, [one.request_id]: event.target.checked })}
                />
                <span className="min-w-0 flex-1 basis-48">{nameOf(one)}</span>
                <Money halalas={one.amount} unit />
              </label>
              {why ? <p className="ps-7 text-danger-fg">{t(why)}</p> : null}
            </li>
          );
        })}
      </ul>
      <p className="text-xs text-muted-foreground">{t('adjust.requests.way')}</p>
      <div role="alert" className="empty:hidden">
        {failed ? <InlineMessage tone="warning">{t(failed)}</InlineMessage> : null}
      </div>
      {chosen.length > room ? <p>{t('adjust.requests.noRoom', { n: room })}</p> : null}
      <Button type="button" variant="outline" size="sm" className="self-start max-sm:h-11" disabled={saving || chosen.length === 0 || chosen.length > room} onClick={() => void take()}>
        <PlusIcon aria-hidden="true" />
        {t('adjust.requests.take')}
      </Button>
    </section>
  );
}
