import { useMemo } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { peopleApi } from './peopleApi';
import type { OrgUnit, Position } from './peopleTypes';

export interface NamedOption {
  id: string;
  name_ar: string;
  name_en: string;
}

/**
 * Legal entities, org units and positions (each one call; the contract returns ids on employees).
 * A failed lookup only loses names/options — screens still show their own data.
 */
export function usePeopleLookups() {
  const client = useApiClient();
  const entities = useApiLoad(() => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 100 } } }), [client]);
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const positions = useApiLoad(() => peopleApi.listPositions(client), [client]);

  return useMemo(() => {
    const entityList: NamedOption[] =
      entities.state.status === 'ready'
        ? entities.state.data.items.map((e) => ({ id: e.id, name_ar: e.name_ar, name_en: e.name_en }))
        : [];
    const unitList: OrgUnit[] = units.state.status === 'ready' ? units.state.data.items : [];
    const positionList: Position[] = positions.state.status === 'ready' ? positions.state.data.items : [];
    return {
      entities: entityList,
      units: unitList,
      positions: positionList,
      entity: (id: string | null) => entityList.find((e) => e.id === id) ?? null,
      unit: (id: string | null) => unitList.find((u) => u.id === id) ?? null,
      position: (id: string | null) => positionList.find((p) => p.id === id) ?? null,
    };
  }, [entities.state, units.state, positions.state]);
}
