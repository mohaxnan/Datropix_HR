import type { Band, BandColumns } from '../groupedTable';
import { type ColumnId, isItemColumn, wholeItem } from '../tableView';

// The old look has a column only for what somebody in it has (T-0278): the whole run, or those the search and the filters found.

export interface AmountsOfRow {
  amounts: ReadonlyMap<string, number>;
  /** His items were not sent although he has pay: he may have any of them. */
  withheld: boolean;
}

/** Whether nobody of these rows has anything of an item. `entered`: what was entered for them and is in no amount yet. `inRun`: the items with an amount in the whole run. */
export function emptyFor(rows: readonly AmountsOfRow[], entered: readonly string[], inRun: ReadonlySet<string>): (id: string) => boolean {
  const had = new Set(entered);
  for (const { amounts } of rows) for (const [id, amount] of amounts) if (amount !== 0) had.add(id);
  const notKnown = rows.some(({ withheld }) => withheld);
  return (id) => !had.has(id) && !(notKnown && inRun.has(wholeItem(id)));
}

const GO_WHOLE: Partial<Record<Band, string>> = { additions: 'EARNING:', deductions: 'DEDUCTION:' };

/** The bands without the empty items; additions or deductions nobody has go with their total. `every`: the items of each band, also those the reader hid, whose total stays. `entered`: with one of these the total stays too, and says that it waits. `hasTotal`: the total of the band is not 0, or not known, for somebody: then it stays although no item of it is known (q1177-2). */
export function withoutEmpty(bands: readonly BandColumns[], every: ReadonlyMap<Band, readonly ColumnId[]>, isEmpty: (id: string) => boolean, entered: readonly string[] = [], hasTotal: (band: Band) => boolean = () => false): BandColumns[] {
  return bands
    .filter(({ band }) => {
      const kind = GO_WHOLE[band];
      return !kind || hasTotal(band) || !(every.get(band) ?? []).every(isEmpty) || entered.some((id) => id.startsWith(kind));
    })
    .map(({ band, columns }) => ({ band, columns: columns.filter((id) => !isItemColumn(id) || !isEmpty(id)) }));
}
