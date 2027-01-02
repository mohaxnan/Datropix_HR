import { instantToCivilDate } from '@datropix/date-utils';
import type { ActivityItem, AddedPerson } from './monthsContract';

/** The log under its days in Riyadh, in the order the server gives it: the newest first. */
export function byDay(items: readonly ActivityItem[]): Array<{ day: string; items: ActivityItem[] }> {
  const days: Array<{ day: string; items: ActivityItem[] }> = [];
  for (const item of items) {
    const day = instantToCivilDate(item.at);
    const last = days.at(-1);
    if (last?.day === day) last.items.push(item);
    else days.push({ day, items: [item] });
  }
  return days;
}

/** The sentence of an act (`runLog.act.*`). A run is opened again by hand, or because its lock was refused over a change. */
export const actOf = ({ action, reason_code: code }: Pick<ActivityItem, 'action' | 'reason_code'>): string => (action === 'REOPENED' && code !== 'REOPENED_BY_HAND' ? 'REOPENED_BY_CHANGE' : action);

export const ADDED_TABS = ['new', 'moved'] as const;
export type AddedTab = (typeof ADDED_TABS)[number];

/** Moved here from another pay group, or paid by none before. */
export const addedIn = (items: readonly AddedPerson[], tab: AddedTab): AddedPerson[] => items.filter((item) => (item.moved_from_group === null) === (tab === 'new'));
