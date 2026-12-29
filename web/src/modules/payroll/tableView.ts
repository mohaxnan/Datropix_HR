import type { RunItem } from './payrollModel';
import type { PayslipEmployee } from './payrollTypes';
import { ROW_FACTS, type RowFact, factNames, payMethodOf } from './runSelectionModel';

// How one person looks at the run's table (T-0201): which columns, in which order, sorted by what, whom.

const AMOUNT_COLUMNS = ['basic', 'allowances', 'overtime', 'deductions', 'gosi', 'net', 'diff'] as const;
export type AmountColumn = (typeof AMOUNT_COLUMNS)[number];
/**
 * The totals of the grouped table (T-0235): the salary and the additions (the server's groups), every earning, every
 * deduction (GOSI too), and the employer's share. Each cell is an amount the server sent, never a sum made here.
 */
export const TOTAL_COLUMNS = ['fixedPay', 'additionTotal', 'gross', 'deductionTotal', 'employer'] as const;
export type TotalColumn = (typeof TOTAL_COLUMNS)[number];
/** One item of the run as a column of its own: `itemKey` of its lines. */
export type ItemColumn = `${'EARNING' | 'DEDUCTION'}:${string}`;
export type ColumnId = RowFact | AmountColumn | TotalColumn | ItemColumn;
export type SortBy = 'employee' | ColumnId;
export interface Sort {
  by: SortBy;
  down: boolean;
}
/**
 * `grouped`: one column per item of the run under the bands employee | salary and allowances | deductions | payment
 * (T-0235). `compact`: the totals, with the columns the person chose (T-0201). A phone always shows the compact one.
 */
export type TableLayout = 'grouped' | 'compact';
/** The look of the run page around the same figures and people (T-0278 S2): the new one, or the one with cards and pages. */
export type TableDesign = 'new' | 'old';
export interface TableView {
  design: TableDesign;
  layout: TableLayout;
  /** Shown columns of the compact table in their order; the employee always comes first and is not in the list. */
  columns: readonly ColumnId[];
  /** What the reader added to the grouped table, in his order. The totals and the net are always there. */
  extra: readonly ExtraColumn[];
  /** Items the reader took out of the grouped table (T-0278 S4). Their amounts stay in the totals. */
  hidden: readonly ItemColumn[];
  /** Lower rows in the grouped table, for more people on one screen. */
  dense: boolean;
  /** Null = by employee number, as the server sends them. */
  sort: Sort | null;
}

/** The columns the reader may add to the grouped table. */
export const EXTRA_COLUMNS = ['jobTitle', 'department', 'location', 'nationality', 'hireDate', 'payment', 'code', 'employmentKind', 'workDays', 'gross', 'employer', 'diff'] as const;
export type ExtraColumn = (typeof EXTRA_COLUMNS)[number];
export const isExtraColumn = (id: unknown): id is ExtraColumn => (EXTRA_COLUMNS as readonly unknown[]).includes(id);
const DEFAULT_EXTRA: readonly ExtraColumn[] = [];

export const DEFAULT_VIEW: TableView = { design: 'new', layout: 'grouped', columns: AMOUNT_COLUMNS, extra: DEFAULT_EXTRA, hidden: [], dense: false, sort: null };

export const isItemColumn = (id: string): id is ItemColumn => /^(EARNING|DEDUCTION):\w{1,64}$/.test(id);
export const isFactColumn = (id: string): id is RowFact => (ROW_FACTS as readonly string[]).includes(id);
export const isTotalColumn = (id: string): id is TotalColumn => (TOTAL_COLUMNS as readonly string[]).includes(id);
const isColumn = (id: unknown): id is ColumnId =>
  typeof id === 'string' && (isFactColumn(id) || (AMOUNT_COLUMNS as readonly string[]).includes(id) || isTotalColumn(id) || isItemColumn(id));

/** Everything this run can show, in the order of the standard table: an item stands after its total. */
export function offeredColumns(facts: readonly RowFact[], items: Record<'allowances' | 'deductions', readonly RunItem[]>): ColumnId[] {
  return [
    ...facts,
    ...AMOUNT_COLUMNS.flatMap((id): ColumnId[] =>
      id === 'allowances' || id === 'deductions' ? [id, ...items[id].map((item) => `${item.kind}:${item.code}`).filter(isItemColumn)] : [id],
    ),
  ];
}

// --- sorting ---------------------------------------------------------------------------------------

/** Words start at the first letter, amounts at the largest. */
const startsDown = (by: SortBy) => by !== 'employee' && (by === 'workDays' || !isFactColumn(by));

/** One press sorts, the second turns it round, the third goes back to the employee number. */
export function nextSort(sort: Sort | null, by: SortBy): Sort | null {
  if (sort?.by !== by) return { by, down: startsDown(by) };
  return sort.down === startsDown(by) ? { by, down: !sort.down } : null;
}

/** Nobody can see any more what the table is sorted by when that column is hidden: then it is not sorted. */
export function withoutLostSort(view: TableView): TableView {
  const by = view.sort?.by;
  if (!by || by === 'employee') return view;
  const lost = view.layout === 'compact' ? !view.columns.includes(by) : isItemColumn(by) ? view.hidden.includes(by) : isExtraColumn(by) && !view.extra.includes(by);
  return lost ? { ...view, sort: null } : view;
}

/** Equal rows keep their order; a row without a value stands last in both directions. */
export function sorted<Row>(rows: readonly Row[], down: boolean, valueOf: (row: Row) => string | number | null, locale: string): Row[] {
  const words = new Intl.Collator(locale, { numeric: true });
  return rows
    .map((row) => ({ row, value: valueOf(row) }))
    .sort((a, b) => {
      if (a.value === null || b.value === null) return Number(a.value === null) - Number(b.value === null);
      const order =
        typeof a.value === 'number' && typeof b.value === 'number' ? a.value - b.value : words.compare(String(a.value), String(b.value));
      return down ? -order : order;
    })
    .map(({ row }) => row);
}

// --- filters ---------------------------------------------------------------------------------------

export const FILTER_FACTS = ['payment', 'nationality', 'location', 'department', 'jobTitle'] as const;
export type FilterFact = (typeof FILTER_FACTS)[number];
/** The values wanted of each fact: one of them is enough, and every fact counts. Never stored: somebody who comes back must not miss people without knowing it. */
export type Filters = Partial<Record<FilterFact, readonly string[]>>;
/** What there is to choose from, for the facts the server sends. */
export type FilterOptions = Partial<Record<FilterFact, readonly FilterOption[]>>;

export const NOT_RECORDED = 'NONE';
export const NON_SAUDI = 'NON_SAUDI';
const SAUDI = 'SAU';

/** What a person is filtered by. Two departments with the same names count as one. */
export function filterKey(person: PayslipEmployee | undefined, fact: FilterFact): string {
  if (!person) return NOT_RECORDED;
  if (fact === 'payment') return payMethodOf(person);
  if (fact === 'nationality') return person.nationality || NOT_RECORDED;
  const [ar, en] = factNames(person, fact);
  return ar || en ? JSON.stringify([ar, en]) : NOT_RECORDED;
}

export function passes(person: PayslipEmployee | undefined, filters: Filters): boolean {
  return FILTER_FACTS.every((fact) => {
    const wanted = filters[fact];
    if (!wanted?.length) return true;
    const key = filterKey(person, fact);
    return wanted.some((one) => (one === NON_SAUDI ? key !== SAUDI && key !== NOT_RECORDED : key === one));
  });
}

export interface FilterOption {
  value: string;
  label: string;
}

/** The values the people of this run have, by label; "not recorded" last. */
export function filterOptions(
  people: ReadonlyArray<PayslipEmployee | undefined>,
  fact: FilterFact,
  label: (person: PayslipEmployee) => string | null,
  words: { notRecorded: string; nonSaudi: string },
  locale: string,
): FilterOption[] {
  const found = new Map<string, string>();
  for (const person of people) {
    const value = filterKey(person, fact);
    if (!found.has(value)) found.set(value, (value !== NOT_RECORDED && person && label(person)) || words.notRecorded);
  }
  const options = [...found].map(([value, text]) => ({ value, label: text }));
  const known = sorted(options.filter(({ value }) => value !== NOT_RECORDED), false, (option) => option.label, locale);
  const foreign = fact === 'nationality' && known.some(({ value }) => value !== SAUDI);
  return [
    ...(foreign ? [{ value: NON_SAUDI, label: words.nonSaudi }] : []),
    ...known,
    ...options.filter(({ value }) => value === NOT_RECORDED),
  ];
}

/** A filter whose value left the run (after a recalculation) is dropped, so that nobody is hidden without a reason on screen. */
export function validFilters(filters: Filters, options: FilterOptions): Filters {
  return Object.fromEntries(
    FILTER_FACTS.flatMap((fact) => {
      const valid = (filters[fact] ?? []).filter((wanted) => options[fact]?.some(({ value }) => value === wanted));
      return valid.length > 0 ? [[fact, valid]] : [];
    }),
  );
}

// --- remembered per user ---------------------------------------------------------------------------

/** Before T-0201 one choice for everybody who used the browser. */
const OLD_KEY = 'datropix.payroll.run-columns';
/** `who` is the membership: one person in one company. */
export const viewKey = (who: string) => `datropix.payroll.table.${who}`;

/** The view this person left in this browser; nothing is remembered for nobody in particular. Only column ids are stored, no names and no amounts. Storage may be blocked. */
export function loadView(who: string | undefined): TableView {
  try {
    window.localStorage.removeItem(OLD_KEY);
    const stored = JSON.parse((who && window.localStorage.getItem(viewKey(who))) || 'null') as {
      design?: unknown;
      layout?: unknown;
      columns?: unknown;
      extra?: unknown;
      hidden?: unknown;
      dense?: unknown;
      sort?: Partial<Sort> | null;
    } | null;
    const design: TableDesign = stored?.design === 'old' ? 'old' : 'new';
    // Chosen before T-0235 there was no layout: everybody starts with the grouped table once.
    const layout: TableLayout = stored?.layout === 'compact' ? 'compact' : 'grouped';
    // Stored before slice 2 there was no choice for the grouped table: it starts with the standard one.
    const extra = Array.isArray(stored?.extra) ? [...new Set(stored.extra.filter(isExtraColumn))] : DEFAULT_EXTRA;
    const hidden = Array.isArray(stored?.hidden) ? [...new Set(stored.hidden.filter((id): id is ItemColumn => typeof id === 'string' && isItemColumn(id)))] : [];
    const dense = stored?.dense === true;
    if (!Array.isArray(stored?.columns)) return { ...DEFAULT_VIEW, design, layout, extra, hidden, dense };
    const by = stored.sort?.by;
    return {
      design,
      layout,
      extra,
      hidden,
      dense,
      columns: [...new Set(stored.columns.filter(isColumn))],
      sort: by === 'employee' || isColumn(by) ? { by, down: stored.sort?.down === true } : null,
    };
  } catch {
    return DEFAULT_VIEW;
  }
}

export function saveView(who: string | undefined, view: TableView): void {
  if (!who) return;
  try {
    window.localStorage.setItem(viewKey(who), JSON.stringify({ design: view.design, layout: view.layout, columns: view.columns.filter(isColumn), extra: view.extra.filter(isExtraColumn), hidden: view.hidden.filter(isItemColumn), dense: view.dense, sort: view.sort }));
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}
