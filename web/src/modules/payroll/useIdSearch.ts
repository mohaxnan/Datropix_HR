import type { Schemas } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { peopleApi } from '@/modules/people/peopleApi';

/** A Saudi national ID or an iqama number: the employee list matches exactly these 10 digits. */
export const ID_NUMBER = /^\d{10}$/;

export interface IdSearch {
  /** The reader may search by identity number: only with the right to read employees. */
  may: boolean;
  /** The number asked for now; null when the search is no identity number or the reader may not. */
  asked: string | null;
  /** The employees of the run's legal entity with this number (at most one). */
  state: LoadState<ReadonlySet<string>>;
}

/**
 * Search of the run's table by national ID or iqama number (T-0235). The run's payslips never carry the number: the
 * server finds the employee and checks the right; the web never sees the number of anybody else.
 */
export function useIdSearch(query: string, legalEntityId: string): IdSearch {
  const client = useApiClient();
  const may = usePermissions().can(PERMISSION.employeeRead);
  const number = query.trim();
  const asked = may && ID_NUMBER.test(number) ? number : null;
  const found = useApiLoad<Schemas['EmployeePage'] | null>(
    () =>
      asked
        ? peopleApi.listEmployees(client, { q: asked, legal_entity_id: legalEntityId, limit: 5 })
        : Promise.resolve({ data: null, response: new Response() }),
    [client, asked, legalEntityId],
  );
  const state: LoadState<ReadonlySet<string>> =
    found.state.status === 'ready' ? { status: 'ready', data: new Set(found.state.data?.items.map(({ id }) => id) ?? []) } : found.state;
  return { may, asked, state };
}
