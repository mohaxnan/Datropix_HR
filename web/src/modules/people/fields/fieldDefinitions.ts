import type { ApiClient, Schemas } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';

type FieldList = Schemas['CustomFieldList'];

/** How long a read list of field definitions is used again before it is asked anew. */
export const DEFINITIONS_FRESH_MS = 5 * 60_000;

interface Cached {
  at: number;
  result: Promise<ClientResult<FieldList>>;
}

/** One cache per API client (one per session; every test makes its own client, so tests never share it). */
const cache = new WeakMap<ApiClient, Cached>();

/**
 * The company's field definitions (not archived), read once and shared by the employee list and the add-employee
 * form (q577-3). A failed read is not kept. Every change of a definition (`fieldsApi`) forgets it.
 */
export function cachedFieldDefinitions(client: ApiClient, now: number = Date.now()): Promise<ClientResult<FieldList>> {
  const kept = cache.get(client);
  if (kept && now - kept.at < DEFINITIONS_FRESH_MS) return kept.result;
  const result = client.GET('/v1/people/custom-fields', { params: { query: {} } }) as Promise<ClientResult<FieldList>>;
  cache.set(client, { at: now, result });
  void result.then(
    (answer) => {
      if (!answer.response.ok && cache.get(client)?.result === result) cache.delete(client);
    },
    () => {
      if (cache.get(client)?.result === result) cache.delete(client);
    },
  );
  return result;
}

/** A definition was added, changed, removed or restored: the next reader asks the server. */
export function forgetFieldDefinitions(client: ApiClient): void {
  cache.delete(client);
}

/** The definitions through the cache, as a screen's load state. */
export function useFieldDefinitions() {
  const client = useApiClient();
  return useApiLoad(() => cachedFieldDefinitions(client), [client]);
}
