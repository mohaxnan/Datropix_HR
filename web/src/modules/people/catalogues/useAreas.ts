import { useMemo } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useBilingual } from '../peopleUi';
import { type Area, cataloguesApi } from './cataloguesApi';

/**
 * The company's areas (T-0249 S2) for the screens that name or filter by them (the employee list). A failed
 * read only loses names and choices: the screen shows its own data.
 */
export function useAreas() {
  const client = useApiClient();
  const { locale } = useBilingual();
  const { state } = useApiLoad(() => cataloguesApi.listAreas(client), [client]);
  return useMemo(() => {
    const items: Area[] = state.status === 'ready' ? state.data.items : [];
    return {
      items,
      /** The name in the reader's language; null when unknown (not read yet, or not readable). */
      name: (id: string | null | undefined) => {
        const area = id ? items.find((item) => item.id === id) : undefined;
        if (!area) return null;
        return locale === 'ar' ? area.name_ar : area.name_en;
      },
    };
  }, [state, locale]);
}
