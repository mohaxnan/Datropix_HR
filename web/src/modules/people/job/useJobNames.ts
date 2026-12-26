import type { ApiClient } from '@datropix/api-client';
import { useMemo } from 'react';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useCatalogues } from '../catalogues/useCatalogues';
import { peopleApi } from '../peopleApi';
import { useBilingual } from '../peopleUi';
import { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type EmploymentField, type WorkLocation, jobApi } from './jobApi';

interface Person {
  full_name_ar: string;
  full_name_en: string;
}

/** The people named by a list of changes: from one page of the directory, the rest one by one. */
async function loadPeople(client: ApiClient, ids: readonly string[]): Promise<ClientResult<Map<string, Person>>> {
  const people = new Map<string, Person>();
  if (ids.length === 0) return { data: people, response: new Response(null, { status: 200 }) };
  const directory = await peopleApi.listEmployees(client, { limit: 200 });
  for (const person of directory.data?.items ?? []) people.set(person.id, person);
  const missing = ids.filter((id) => !people.has(id));
  const found = await Promise.all(missing.map((id) => peopleApi.getEmployee(client, id)));
  for (const { data } of found) if (data) people.set(data.id, data);
  return { data: people, response: new Response(null, { status: 200 }) };
}

/** Names for the ids a change carries. `employeeIds` = the managers that appear in it. */
export function useJobNames(employeeIds: ReadonlyArray<string | null>) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const lookups = usePeopleLookups();
  const catalogues = useCatalogues();
  const locations = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const wanted = useMemo(() => [...new Set(employeeIds.filter((id): id is string => id !== null))].sort().join(' '), [employeeIds]);
  const people = useApiLoad(() => loadPeople(client, wanted ? wanted.split(' ') : []), [client, wanted]);

  const list: WorkLocation[] = locations.state.status === 'ready' ? locations.state.data.items : [];
  const loading = people.state.status === 'loading' || locations.state.status === 'loading' || catalogues.loading;

  /** The name behind an id in the reader's language; null = "none". */
  function name(field: EmploymentField, id: string | null): string {
    if (id === null) return t('job.none');
    const unit = field === 'ORG_UNIT' ? lookups.unit(id) : null;
    if (unit) return pick(unit.name_ar, unit.name_en);
    const position = field === 'POSITION' ? lookups.position(id) : null;
    if (position) return pick(position.title_ar, position.title_en);
    const location = field === 'WORK_LOCATION' ? list.find((item) => item.id === id) : null;
    if (location) return pick(location.name_ar, location.name_en);
    const value = field === 'BUSINESS_UNIT' || field === 'GRADE' ? catalogues.name(field, id) : null;
    if (value) return value;
    const person = field === 'MANAGER' && people.state.status === 'ready' ? people.state.data.get(id) : null;
    if (person) return pick(person.full_name_ar, person.full_name_en);
    return loading ? '…' : t('job.unknown');
  }

  return { name, lookups, catalogues, locations: list, locationsState: locations.state };
}
export type JobNames = ReturnType<typeof useJobNames>;
