import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import { reportsApi } from '@/modules/reports/reportsApi';
import { sheetApi } from './sheetApi';
import { monthOf, monthRange, shiftMonth } from '@/modules/leave/leaveModel';
import { PERMISSION, type Permissions } from '@/lib/permissions';
import type { TimeSheetListItem } from './sheetTypes';

/** A sheet the caller may open: of a legal entity, or of one of its pay groups. `sheet` = what the list of sheets says about this month. */
export interface EntityRow {
  readonly id: string;
  readonly name_ar: string;
  readonly name_en: string;
  readonly group: TimeSheetListItem['pay_group'] | null;
  readonly sheet: Pick<TimeSheetListItem, 'status' | 'employees' | 'from' | 'to'> | null;
}

/**
 * The sheets within the caller's reach: a manager finds his own without any company permission. Someone
 * who only views attendance is refused that list, and the company's legal entities answer for him.
 */
export async function findSheets(client: ApiClient, month: string): Promise<ClientResult<{ items: EntityRow[] }>> {
  const sheets = await sheetApi.list(client, month);
  if (sheets.data) {
    const items = sheets.data.items.map(({ legal_entity_id, name_ar, name_en, pay_group, status, employees, from, to }) => ({
      id: legal_entity_id,
      name_ar,
      name_en,
      group: pay_group ?? null,
      sheet: { status, employees, from, to },
    }));
    return { data: { items }, response: sheets.response };
  }
  if (sheets.response.status !== 403) return sheets;
  const entities = await reportsApi.legalEntities(client);
  if (!entities.data) return entities;
  return {
    data: { items: entities.data.items.map(({ id, name_ar, name_en }) => ({ id, name_ar, name_en, group: null, sheet: null })) },
    response: entities.response,
  };
}

const SHEET_CODES = [PERMISSION.timeSheetReview, PERMISSION.timeSheetManage, PERMISSION.timeSheetConfirm];

/**
 * The reader is the named reviewer of this sheet's pay group (T-0288): the server lists it for him although he holds none of
 * the rights of the sheets. He decides and confirms there, and nowhere else.
 */
export const isNamedReviewer = (row: EntityRow | undefined, { can }: Permissions): boolean =>
  !!row?.group && row.sheet !== null && !SHEET_CODES.some((code) => can(code));

/** Tells the sheets of a list apart: a legal entity can have one of its own and one for each pay group. */
export const rowKey = ({ id, group }: Pick<EntityRow, 'id' | 'group'>): string => (group ? `${id}|${group.id}` : id);

/** The days are not those of the calendar month: they have to be said. */
export function ownDays(month: string, days: { from?: string; to?: string } | null | undefined): { from: string; to: string } | null {
  if (!days?.from || !days.to) return null;
  const whole = monthRange(month);
  return days.from === whole.from && days.to === whole.to ? null : { from: days.from, to: days.to };
}

/** The latest month with a sheet: this one, or the next once a pay group has passed its cut-off day and its next days run. */
export function lastSheetMonth(list: readonly EntityRow[], month: string, today: string): string {
  const now = monthOf(today);
  return month > now || (month === now && list.some(({ group, sheet }) => group && sheet?.to && sheet.to < today)) ? shiftMonth(now, 1) : now;
}

/** What `rowKey` says of a sheet, for a link or a choice. */
export interface SheetChoice {
  readonly id: string;
  readonly group: string | null;
}
export const sheetKeyText = ({ id, group }: SheetChoice): string => (group ? `${id}|${group}` : id);
export function readSheetKey(text: string): SheetChoice {
  const [id = '', group = ''] = text.split('|');
  return { id, group: group || null };
}

/**
 * The sheet to open: the one asked for, never another in its place; without one the only sheet there is, else the one
 * used last. When the list could not be read a link still opens, and the server checks the access again.
 */
export function chooseSheet(list: readonly EntityRow[], unread: boolean, asked: SheetChoice | null, last: SheetChoice | null = null): SheetChoice | null {
  const known = (one: SheetChoice | null) => (one && (unread || list.some((row) => rowKey(row) === sheetKeyText(one))) ? one : null);
  if (asked) return known(asked);
  return list.length === 1 ? { id: list[0]!.id, group: list[0]!.group?.id ?? null } : known(last);
}
