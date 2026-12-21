import type { ApiClient, Schemas } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useOptionalSession } from '@/modules/auth/session';

type FieldList = Schemas['CustomFieldList'];

/** How long a read list of field definitions is used again before it is asked anew. */
export const DEFINITIONS_FRESH_MS = 5 * 60_000;

interface Cached {
  /** Whose list it is: the company and the membership that read it (q584 B1: never another company's fields). */
  scope: string;
  at: number;
  result: Promise<ClientResult<FieldList>>;
}

/** One entry per API client, for ONE scope only: another company or person replaces it, never reads it. */
const cache = new WeakMap<ApiClient, Cached>();

/** The scope of a cached list: `<tenant_id>|<membership_id>`; '' outside a session (tests, error pages). */
export function definitionsScope(session: { tenant_id: string; membership_id: string } | null | undefined): string {
  return session ? `${session.tenant_id}|${session.membership_id}` : '';
}

/**
 * The company's field definitions (not archived), read once and shared by the employee list and the add-employee
 * form (q577-3). Kept per company and membership: after a company switch the next reader asks the server. A failed
 * read is not kept. Every change of a definition (`fieldsApi`) forgets it.
 */
export function cachedFieldDefinitions(client: ApiClient, scope: string, now: number = Date.now()): Promise<ClientResult<FieldList>> {
  const kept = cache.get(client);
  if (kept && kept.scope === scope && now - kept.at < DEFINITIONS_FRESH_MS) return kept.result;
  const result = client.GET('/v1/people/custom-fields', { params: { query: {} } }) as Promise<ClientResult<FieldList>>;
  cache.set(client, { scope, at: now, result });
  const drop = () => {
    if (cache.get(client)?.result === result) cache.delete(client);
  };
  void result.then((answer) => {
    if (!answer.response.ok) drop();
  }, drop);
  return result;
}

/** A definition was added, changed, removed or restored: the next reader asks the server. */
export function forgetFieldDefinitions(client: ApiClient): void {
  cache.delete(client);
}

/** The definitions of the session's company through the cache, as a screen's load state. */
export function useFieldDefinitions() {
  const client = useApiClient();
  const state = useOptionalSession()?.state;
  const scope = definitionsScope(state?.status === 'signed-in' ? state.session : null);
  return useApiLoad(() => cachedFieldDefinitions(client, scope), [client, scope]);
}
