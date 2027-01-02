import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, type ClientResult, callApi, isUnsure } from '@/lib/apiResult';
import { type InvitationFilters, type InvitationResult, type InvitationRow, MAX_BULK, matchesSearch } from './invitationsModel';

export const PAGE_SIZE = 50;
const LARGEST_PAGE = 200;

/** Without a state the server lists who has not accepted; who accepted is a list of its own. */
type Part = undefined | 'ACCEPTED' | 'WAITING' | 'EXPIRED' | 'NEVER_INVITED';
/** Where the next page begins: the part of the list, and the server's cursor in it. */
export interface Place {
  part: number;
  cursor?: string;
}

export interface Listed {
  items: InvitationRow[];
  next: Place | null;
  /** The reader sees only some employees. */
  limited: boolean;
}

type Where = Pick<InvitationFilters, 'org_unit_id' | 'work_location_id'>;
const partsOf = (state: InvitationFilters['state']): readonly Part[] => (state ? [state] : [undefined, 'ACCEPTED']);

/**
 * One page. «Everybody» is two lists of the server, one after the other: first who has not accepted, then who has. A page
 * that the first does not fill is filled from the second.
 */
async function readPage(client: ApiClient, parts: readonly Part[], where: Where, from: Place, size: number): Promise<ClientResult<Listed>> {
  const ask = ({ part, cursor }: Place, limit: number) =>
    client.GET('/v1/people/invitations', {
      params: {
        query: {
          limit,
          ...(parts[part] ? { state: parts[part] } : {}),
          ...(where.org_unit_id ? { org_unit_id: where.org_unit_id } : {}),
          ...(where.work_location_id ? { work_location_id: where.work_location_id } : {}),
          ...(cursor ? { cursor } : {}),
        },
      },
    });
  const items: InvitationRow[] = [];
  let place = from;
  for (;;) {
    // A full page asks the next part only whether it has anybody, so «more» is never offered for nothing.
    const full = items.length >= size;
    const answer = await ask(place, full ? 1 : size - items.length);
    if (!answer.data) return { error: answer.error, response: answer.response };
    const { data } = answer;
    const done = (next: Place | null) => ({ data: { items, next, limited: data.limited }, response: answer.response });
    if (full) return done(data.items.length > 0 ? place : null);
    // Somebody may accept between the two reads.
    items.push(...data.items.filter((row) => !items.some((one) => one.id === row.id)));
    if (data.page.next_cursor) return done({ ...place, cursor: data.page.next_cursor });
    if (place.part + 1 >= parts.length) return done(null);
    place = { part: place.part + 1 };
  }
}

async function readAll(client: ApiClient, parts: readonly Part[], where: Where): Promise<ClientResult<Listed>> {
  const items = new Map<string, InvitationRow>();
  let place: Place = { part: 0 };
  for (;;) {
    const answer = await readPage(client, parts, where, place, LARGEST_PAGE);
    if (!answer.data) return answer;
    for (const row of answer.data.items) items.set(row.id, row);
    if (!answer.data.next) return { data: { ...answer.data, items: [...items.values()] }, response: answer.response };
    place = answer.data.next;
  }
}

/** The tracker's calls (`/v1/people/invitations*`), the generated client only. */
export const invitationsApi = {
  /**
   * The list of the page. The server has no search, so a search reads the whole list the filters find and looks in it:
   * never only in what happens to be shown.
   */
  async list(client: ApiClient, filters: InvitationFilters, from: Place = { part: 0 }): Promise<ClientResult<Listed>> {
    const parts = partsOf(filters.state);
    if (!filters.q) return readPage(client, parts, filters, from, PAGE_SIZE);
    const all = await readAll(client, parts, filters);
    return all.data ? { ...all, data: { ...all.data, items: all.data.items.filter((row) => matchesSearch(row, filters.q)) } } : all;
  },
  /** Everybody who has not accepted, for choosing whom to invite. */
  open: (client: ApiClient) => readAll(client, [undefined], { org_unit_id: '', work_location_id: '' }),
  counts: (client: ApiClient, { org_unit_id, work_location_id }: Where) =>
    client.GET('/v1/people/invitations/counts', {
      params: { query: { ...(org_unit_id ? { org_unit_id } : {}), ...(work_location_id ? { work_location_id } : {}) } },
    }),
};

export type BulkAction = { kind: 'send'; roleCodes: readonly string[] } | { kind: 'resend' } | { kind: 'cancel' };

export interface BulkOutcome {
  /** What the server answered, row by row. */
  results: InvitationResult[];
  /** The call that stopped the rest; what it named may or may not be done when no answer came. */
  failure: ApiFailure | null;
  /** Rows without an answer. */
  unanswered: number;
}

/**
 * Why nothing was done at all, for the dialog to say. Null once something was answered, and when no answer came to the
 * first call either: people may have got their mail then, so the page says it and reads the list again. The server
 * answers `SERVICE_UNAVAILABLE` before the first person only, so that one is sure.
 */
export function refusalOf({ results, failure }: BulkOutcome): ApiFailure | null {
  if (!failure || results.length > 0) return null;
  return failure.code === 'SERVICE_UNAVAILABLE' || !isUnsure(failure) ? failure : null;
}

/** Runs an action over any number of rows, as many calls as the server's limit asks for. Stops at the first that fails. */
export async function runBulk(client: ApiClient, action: BulkAction, ids: readonly string[]): Promise<BulkOutcome> {
  const results: InvitationResult[] = [];
  for (let start = 0; start < ids.length; start += MAX_BULK) {
    const part = ids.slice(start, start + MAX_BULK);
    const outcome = await callApi(() =>
      action.kind === 'send'
        ? client.POST('/v1/people/invitations/send', { body: { ids: part, role_codes: [...action.roleCodes] } })
        : action.kind === 'resend'
          ? client.POST('/v1/people/invitations/resend', { body: { ids: part } })
          : client.POST('/v1/people/invitations/cancel', { body: { ids: part } }),
    );
    if (!outcome.ok) return { results, failure: outcome.failure, unanswered: ids.length - start };
    results.push(...outcome.data.results);
  }
  return { results, failure: null, unanswered: 0 };
}
