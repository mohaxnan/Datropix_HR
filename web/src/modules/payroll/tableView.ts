import { type RunItem, itemKey } from './payrollModel';
import type { PayslipEmployee } from './payrollTypes';
import { ROW_FACTS, type RowFact, factNames, isIdentityFact, payMethodOf } from './runSelectionModel';

// How one person looks at the run's table (T-0201): which columns, in which order, sorted by what, whom.

const AMOUNT_COLUMNS = ['basic', 'allowances', 'overtime', 'deductions', 'gosi', 'net', 'diff'] as const;
export type AmountColumn = (typeof AMOUNT_COLUMNS)[number];
/**
 * The totals of the grouped table (T-0235): the salary and the additions (the server's groups), every earning, every
 * deduction (GOSI too), the employer's share, the allowances (the salary without the basic pay), and the cost (the net and
 * the employer's share, without the loans). The wage the social insurance is counted on and both shares together are of each payslip
 * (T-0278 S11); so are his additions paid by hand outside the run, which are in no other amount (T-0280 S3f). Every one is an amount the server sent.
 */
export const TOTAL_COLUMNS = ['fixedPay', 'additionTotal', 'gross', 'deductionTotal', 'employer', 'allowanceTotal', 'cost', 'insurableWage', 'insuranceTotal', 'outsideRun'] as const;
export type TotalColumn = (typeof TOTAL_COLUMNS)[number];
/**
 * One item of the run as a column of its own: `itemKey` of its lines. A loan item of several types has a column for each
 * type instead: the key and the id of the type, or `rest` for what is of none (T-0280). The pay of earlier months has one for
 * the basic salary and one for the allowances, whose keys end with the part (`itemKey`).
 */
export type ItemColumn = `${'EARNING' | 'DEDUCTION'}:${string}`;
/** The way to somebody's payslip or to the notes on him, as a column: nothing to sort by, and no amount. */
export type LinkColumn = 'payslip' | 'notes';
export const isLinkColumn = (id: string): id is LinkColumn => id === 'payslip' || id === 'notes';
export type ColumnId = RowFact | AmountColumn | TotalColumn | ItemColumn | LinkColumn;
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
  /** What stands beside the pay items in the new view, in its order. The totals and the net are always there. */
  extra: readonly ExtraColumn[];
  /** The same for the old view, which starts with the pay items alone. */
  extraOld: readonly ExtraColumn[];
  /** Items the reader took out of the grouped table (T-0278 S4). Their amounts stay in the totals. */
  hidden: readonly ItemColumn[];
  /** Items without an amount in the run have no column in the new view (T-0278 S8); off from the start: every item has its column. */
  hideEmpty: boolean;
  /** The same for the old view, where it follows the search and the filters too; on from the start. */
  hideEmptyOld: boolean;
  /** Lower rows in the grouped table, for more people on one screen. */
  dense: boolean;
  /** Null = by employee number, as the server sends them. */
  sort: Sort | null;
}

/** The columns the reader may add to the grouped table. */
export const EXTRA_COLUMNS = ['jobTitle', 'idNumber', 'department', 'businessUnit', 'location', 'nationality', 'hireDate', 'bank', 'account', 'payment', 'code', 'employmentKind', 'workDays', 'gross', 'cost', 'employer', 'insurableWage', 'insuranceTotal', 'establishment', 'outsideRun', 'diff', 'notes', 'payslip'] as const;
export type ExtraColumn = (typeof EXTRA_COLUMNS)[number];
export const isExtraColumn = (id: unknown): id is ExtraColumn => (EXTRA_COLUMNS as readonly unknown[]).includes(id);
/** On from the start in the new view, beside every pay item: the salary stands next to the name, and only the net is pinned. */
const SINCE_S11: readonly ExtraColumn[] = ['insurableWage', 'insuranceTotal', 'establishment', 'bank', 'account'];
const DEFAULT_EXTRA: readonly ExtraColumn[] = ['workDays', 'employer', ...SINCE_S11, 'payment', 'outsideRun', 'notes', 'payslip'];

export const DEFAULT_VIEW: TableView = { design: 'new', layout: 'grouped', columns: AMOUNT_COLUMNS, extra: DEFAULT_EXTRA, extraOld: [], hidden: [], hideEmpty: false, hideEmptyOld: true, dense: false, sort: null };

/** What is added to the table in the look it has now. */
export const extraOf = (view: Pick<TableView, 'design' | 'extra' | 'extraOld'>): readonly ExtraColumn[] => (view.design === 'old' ? view.extraOld : view.extra);

/** Whether items without an amount have a column in the look it has now. */
export const hidesEmpty = (view: Pick<TableView, 'design' | 'hideEmpty' | 'hideEmptyOld'>): boolean => (view.design === 'old' ? view.hideEmptyOld : view.hideEmpty);

/** How many choices of the reader differ from the standard table of the look he has; its order is no difference. */
export function changedChoices(view: TableView): number {
  const standard = view.design === 'old' ? DEFAULT_VIEW.extraOld : DEFAULT_VIEW.extra;
  const differing = (now: readonly string[], then: readonly string[]) => now.filter((id) => !then.includes(id)).length + then.filter((id) => !now.includes(id)).length;
  if (view.layout !== DEFAULT_VIEW.layout) return 1 + differing(view.columns, DEFAULT_VIEW.columns);
  return differing(extraOf(view), standard) + view.hidden.length + Number(hidesEmpty(view) !== hidesEmpty({ ...DEFAULT_VIEW, design: view.design })) + Number(view.dense);
}

/** The table shows an ID number or an account: only then are they read. */
export const showsIdentity = (view: TableView): boolean => (view.layout === 'compact' ? view.columns : extraOf(view)).some(isIdentityFact);

export const isItemColumn = (id: string): id is ItemColumn => /^(EARNING|DEDUCTION):\w{1,64}(\/(BASIC|ALLOWANCES))?(:([\da-f-]{36}|rest))?$/i.test(id);
/** The whole item of a column that may be a part of it; any other column is itself. */
export const wholeItem = (id: string): string => id.split(':', 2).join(':');
/** The type of loan of a column: its id, `rest`, or undefined for a whole item. */
export const loanTypeOf = (id: string): string | undefined => id.split(':')[2];
export const isFactColumn = (id: string): id is RowFact => (ROW_FACTS as readonly string[]).includes(id);
export const isTotalColumn = (id: string): id is TotalColumn => (TOTAL_COLUMNS as readonly string[]).includes(id);
export const isColumn = (id: unknown): id is ColumnId =>
  typeof id === 'string' && (isFactColumn(id) || (AMOUNT_COLUMNS as readonly string[]).includes(id) || isTotalColumn(id) || isItemColumn(id));

/** Everything this run can show, in the order of the standard table: an item stands after its total. */
export function offeredColumns(facts: readonly RowFact[], items: Record<'allowances' | 'deductions', readonly RunItem[]>, beside: readonly TotalColumn[] = []): ColumnId[] {
  return [
    ...facts,
    ...AMOUNT_COLUMNS.flatMap((id): ColumnId[] =>
      id === 'gosi' ? [id, ...beside] : id === 'allowances' || id === 'deductions' ? [id, ...items[id].map((item) => itemKey(item)).filter(isItemColumn)] : [id],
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
  const lost = view.layout === 'compact' ? !view.columns.includes(by) : isItemColumn(by) ? view.hidden.some((id) => id === wholeItem(by)) : isExtraColumn(by) && !extraOf(view).includes(by);
  return lost ? { ...view, sort: null } : view;
}

/** Equal rows keep their order; a row without a value stands last in both directions, and after it every row that is `last`, in the order they came. */
export function sorted<Row>(rows: readonly Row[], down: boolean, valueOf: (row: Row) => string | number | null, locale: string, last?: (row: Row) => boolean): Row[] {
  if (last) return [...sorted(rows.filter((row) => !last(row)), down, valueOf, locale), ...rows.filter(last)];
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

export const FILTER_FACTS = ['payment', 'bank', 'nationality', 'location', 'department', 'jobTitle', 'employmentKind'] as const;
export type FilterFact = (typeof FILTER_FACTS)[number];
/** The values wanted of each fact: one of them is enough, and every fact counts. Remembered per person (`run/tableAddress.ts`), and always said over the table. */
export type Filters = FactFilters<FilterFact>;
export type FactFilters<Fact extends string> = Partial<Record<Fact, readonly string[]>>;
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
  if (fact === 'bank') return person.bank?.code || NOT_RECORDED;
  if (fact === 'employmentKind') return person.employment_kind || NOT_RECORDED;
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

/** Which standard columns a stored view knows. */
const SINCE = 13;

/** The view this person left in this browser; nothing is remembered for nobody in particular. Only column ids are stored, no names and no amounts. Storage may be blocked. */
export function loadView(who: string | undefined): TableView {
  try {
    window.localStorage.removeItem(OLD_KEY);
    const stored = JSON.parse((who && window.localStorage.getItem(viewKey(who))) || 'null') as {
      design?: unknown;
      layout?: unknown;
      columns?: unknown;
      extra?: unknown;
      extraOld?: unknown;
      since?: unknown;
      hidden?: unknown;
      hideEmpty?: unknown;
      hideEmptyOld?: unknown;
      dense?: unknown;
      sort?: Partial<Sort> | null;
    } | null;
    const design: TableDesign = stored?.design === 'old' ? 'old' : 'new';
    // Chosen before T-0235 there was no layout: everybody starts with the grouped table once.
    const layout: TableLayout = stored?.layout === 'compact' ? 'compact' : 'grouped';
    const extrasOf = (list: unknown) => (Array.isArray(list) ? [...new Set(list.filter(isExtraColumn))] : null);
    const chosen = extrasOf(stored?.extra);
    // Stored before T-0278 S8 (no `extraOld`) nobody had turned the new standard columns off: they are added to his own.
    const before = !Array.isArray(stored?.extraOld);
    // The same once more with what came later (`since`): in S11 before how he is paid, then what is paid outside the run, then the notes.
    const since = typeof stored?.since === 'number' ? stored.since : 0;
    const added: readonly ExtraColumn[] = before ? DEFAULT_EXTRA : [...(since < 11 ? SINCE_S11 : []), ...(since < 12 ? (['outsideRun'] as const) : []), ...(since < SINCE ? (['notes'] as const) : [])];
    const extra = chosen ? [...added, ...chosen.filter((id) => !added.includes(id))] : DEFAULT_EXTRA;
    const extraOld = extrasOf(before ? stored?.extra : stored?.extraOld) ?? [];
    const hideEmpty = stored?.hideEmpty === true;
    // Stored before the old view had its own choice: it starts as everybody's.
    const hideEmptyOld = stored?.hideEmptyOld !== false;
    const hidden = Array.isArray(stored?.hidden) ? [...new Set(stored.hidden.filter((id): id is ItemColumn => typeof id === 'string' && isItemColumn(id)))] : [];
    const dense = stored?.dense === true;
    if (!Array.isArray(stored?.columns)) return { ...DEFAULT_VIEW, design, layout, extra, extraOld, hidden, hideEmpty, hideEmptyOld, dense };
    const by = stored.sort?.by;
    return {
      design,
      layout,
      extra,
      extraOld,
      hidden,
      hideEmpty,
      hideEmptyOld,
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
    window.localStorage.setItem(viewKey(who), JSON.stringify({ since: SINCE, design: view.design, layout: view.layout, columns: view.columns.filter(isColumn), extra: view.extra.filter(isExtraColumn), extraOld: view.extraOld.filter(isExtraColumn), hidden: view.hidden.filter(isItemColumn), hideEmpty: view.hideEmpty, hideEmptyOld: view.hideEmptyOld, dense: view.dense, sort: view.sort }));
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}
