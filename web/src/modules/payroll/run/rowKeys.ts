import type { KeyboardEvent } from 'react';

/** What opens from a cell of the table. */
const OPENS = '[data-amount], [data-cell-button]';

/**
 * The arrow keys go from cell to cell of a row (T-0280 S5). A cell of 0.00 opens too, but is no stop of the Tab key: a
 * table full of them would put hundreds between a reader and the next person.
 */
export function onRowKeys(event: KeyboardEvent<HTMLElement>) {
  const { key, target } = event;
  if ((key !== 'ArrowLeft' && key !== 'ArrowRight') || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  if (!(target instanceof HTMLElement)) return;
  const row = target.closest('tr[data-employee]');
  const name = row?.querySelector<HTMLElement>('th[scope="row"] [data-person-button]');
  if (!row || (target !== name && !target.matches(OPENS))) return;
  const stops = [...(name ? [name] : []), ...row.querySelectorAll<HTMLElement>(OPENS)];
  const onward = (key === 'ArrowLeft') === (getComputedStyle(row).direction === 'rtl');
  const next = stops[stops.indexOf(target) + (onward ? 1 : -1)];
  event.preventDefault();
  next?.focus();
}
