import { useMemo } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useBilingual } from '../peopleUi';
import { type BusinessUnit, type Grade, cataloguesApi } from './cataloguesApi';
import type { CatalogueKind } from './cataloguesModel';

/**
 * The company's business units and grades for the screens that name or offer them (job change, new
 * employee, filters). A failed read only loses names and choices: the screen shows its own data.
 */
export function useCatalogues() {
  const client = useApiClient();
  const { locale } = useBilingual();
  const units = useApiLoad(() => cataloguesApi.listBusinessUnits(client), [client]);
  const grades = useApiLoad(() => cataloguesApi.listGrades(client), [client]);

  return useMemo(() => {
    const unitList: BusinessUnit[] = units.state.status === 'ready' ? units.state.data.items : [];
    const gradeList: Grade[] = grades.state.status === 'ready' ? grades.state.data.items : [];
    const listOf = (kind: CatalogueKind): ReadonlyArray<BusinessUnit | Grade> => (kind === 'BUSINESS_UNIT' ? unitList : gradeList);
    const find = (kind: CatalogueKind, id: string | null | undefined) => (id ? (listOf(kind).find((item) => item.id === id) ?? null) : null);
    return {
      units: unitList,
      grades: gradeList,
      listOf,
      find,
      /** The name in the reader's language; null when unknown (not read yet, or not readable). */
      name: (kind: CatalogueKind, id: string | null | undefined) => {
        const item = find(kind, id);
        if (!item) return null;
        return locale === 'ar' ? item.name_ar : item.name_en;
      },
      loading: units.state.status === 'loading' || grades.state.status === 'loading',
    };
  }, [units.state, grades.state, locale]);
}
export type Catalogues = ReturnType<typeof useCatalogues>;
