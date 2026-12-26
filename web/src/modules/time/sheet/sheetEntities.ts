import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import { reportsApi } from '@/modules/reports/reportsApi';
import { sheetApi } from './sheetApi';
import type { TimeSheetListItem } from './sheetTypes';

/** A legal entity the caller may open; `sheet` = what the list of sheets says about this month. */
export interface EntityRow {
  readonly id: string;
  readonly name_ar: string;
  readonly name_en: string;
  readonly sheet: Pick<TimeSheetListItem, 'status' | 'employees'> | null;
}

/**
 * The sheets within the caller's reach: a manager finds his own without any company permission. Someone
 * who only views attendance is refused that list, and the company's legal entities answer for him.
 */
export async function findSheets(client: ApiClient, month: string): Promise<ClientResult<{ items: EntityRow[] }>> {
  const sheets = await sheetApi.list(client, month);
  if (sheets.data) {
    const items = sheets.data.items.map(({ legal_entity_id, name_ar, name_en, status, employees }) => ({
      id: legal_entity_id,
      name_ar,
      name_en,
      sheet: { status, employees },
    }));
    return { data: { items }, response: sheets.response };
  }
  if (sheets.response.status !== 403) return sheets;
  const entities = await reportsApi.legalEntities(client);
  if (!entities.data) return entities;
  return {
    data: { items: entities.data.items.map(({ id, name_ar, name_en }) => ({ id, name_ar, name_en, sheet: null })) },
    response: entities.response,
  };
}
