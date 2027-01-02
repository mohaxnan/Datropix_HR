import { itemKey } from '../../payrollModel';
import type { RunColumn, RunRowTotals } from '../../payrollTypes';
import type { ColumnId, ItemColumn } from '../../tableView';

// A loan item with more than one type of loan in the run has a column for each type (T-0280), as the server splits it.

type Part = NonNullable<RunColumn['loan_types']>[number];
export type LoanPart = Part & { id: ItemColumn };

const partId = (item: string, type: string | null) => `${item}:${type ?? 'rest'}` as ItemColumn;

/** The parts of each loan item by its key, in the server's order; an item of one type stays one column and is not here. */
export const loanParts = (columns: readonly RunColumn[]): ReadonlyMap<string, readonly LoanPart[]> =>
  new Map(
    columns.flatMap((column) => {
      const item = itemKey(column);
      const types = column.loan_types ?? [];
      return types.length > 1 ? [[item, types.map((type) => ({ ...type, id: partId(item, type.loan_type_id) }))] as const] : [];
    }),
  );

/** What somebody has in these parts, by column. */
export function partAmounts(row: Pick<RunRowTotals, 'loan_types'> | undefined, parts: ReturnType<typeof loanParts>): Array<[ItemColumn, number]> {
  const own = row?.loan_types ?? [];
  return [...parts].flatMap(([item, types]) => {
    const code = item.slice(item.indexOf(':') + 1);
    return types.flatMap(({ id, loan_type_id }) => own.filter((one) => one.code === code && one.loan_type_id === loan_type_id).map(({ amount }): [ItemColumn, number] => [id, amount]));
  });
}

/** The columns with the parts in the place of their item. */
export const withParts = (columns: readonly ColumnId[], parts: ReturnType<typeof loanParts>): ColumnId[] => columns.flatMap((id) => parts.get(id)?.map((part) => part.id) ?? [id]);
