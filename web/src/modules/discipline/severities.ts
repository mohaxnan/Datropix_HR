import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { CategoryNames } from './categories';
import { disciplineApi } from './disciplineApi';
import type { ViolationSeverity, ViolationSeverityLevel } from './disciplineTypes';

// How serious a violation can be, in the words and the order of the company (T-0327). Nothing is deleted: what is not wanted is switched off.

export type SeverityRead = () => ReturnType<typeof disciplineApi.listSeverities>;

export interface SeverityChange extends CategoryNames {
  active: boolean;
  position?: number;
}

/** The names a record carries itself, for who may not read the list. */
export interface OwnSeverityName {
  severity_name_ar?: string | null;
  severity_name_en?: string | null;
}

/** Where a severity stands among the others: its shape and colour. */
export type SeverityRank = 'lowest' | 'middle' | 'highest';

export function rankOf(items: readonly ViolationSeverityLevel[], code: string): SeverityRank | null {
  const at = items.findIndex((one) => one.code === code);
  if (at < 0) return null;
  // The only one is neither more nor less serious than another.
  if (items.length === 1) return 'middle';
  return at === 0 ? 'lowest' : at === items.length - 1 ? 'highest' : 'middle';
}

/** `read`: where many names stand in one list, all of them share one reading of it. */
export function useSeverities(read?: SeverityRead) {
  const client = useApiClient();
  const pick = usePick();
  const { state, reload, setData } = useApiLoad(() => (read ? read() : disciplineApi.listSeverities(client)), [client, read]);
  const items: readonly ViolationSeverityLevel[] = state.status === 'ready' ? state.data.items : [];
  return {
    state,
    items,
    reload,
    /** A new or changed one, in its place, without reading the list again. */
    put: (one: ViolationSeverityLevel) => void setData({ items: [...items.filter(({ code }) => code !== one.code), one].sort((a, b) => a.position - b.position || a.code.localeCompare(b.code)) }),
    rank: (code: ViolationSeverity) => rankOf(items, code),
    /** The code is shown only when nothing names it, never while the names are on their way. */
    name: (code: ViolationSeverity, own?: OwnSeverityName): string => {
      const found = items.find((one) => one.code === code);
      if (found) return pick(found.name_ar, found.name_en);
      return pick(own?.severity_name_ar ?? '', own?.severity_name_en ?? '') || (state.status === 'loading' ? '…' : code);
    },
    /** What a form offers: those in use, and the one it holds already. */
    offered: (held: ViolationSeverity | '' | null | undefined) => items.filter((one) => one.active || one.code === held),
  };
}
export type Severities = ReturnType<typeof useSeverities>;

/** Places are kept this far apart, so that one can be put between two others. */
const STEP = 10;

/**
 * Moves one up (-1) or down (+1): the places to write, usually only its own. Without room between its new neighbours
 * all are numbered again.
 */
export function movedPlaces(items: readonly ViolationSeverityLevel[], index: number, by: -1 | 1): Array<{ item: ViolationSeverityLevel; position: number }> {
  const item = items[index];
  const passed = items[index + by];
  if (!item || !passed) return [];
  const beyond = items[index + 2 * by]?.position ?? (by < 0 ? -1 : passed.position + 2 * STEP);
  const [low, high] = by < 0 ? [beyond, passed.position] : [passed.position, beyond];
  const position = Math.floor((low + high) / 2);
  if (position > low && position < high) return [{ item, position }];
  const order = [...items];
  order[index] = passed;
  order[index + by] = item;
  return order.map((one, at) => ({ item: one, position: (at + 1) * STEP })).filter((one) => one.position !== one.item.position);
}
