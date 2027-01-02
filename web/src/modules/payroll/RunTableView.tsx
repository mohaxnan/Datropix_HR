import { ArrowDownIcon, ArrowUpIcon, ChevronsUpDownIcon, Columns3Icon, EllipsisVerticalIcon, FileDiffIcon, FunnelIcon, SlidersHorizontalIcon, XIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, Select } from '@/components/ui/field';
import { personalParams } from '@/lib/personalParams';
import { cn } from '@/lib/utils';
import { useOptionalSession } from '@/modules/auth/session';
import { type ColumnId, FILTER_FACTS, type FilterFact, type FilterOptions, type Filters, type Sort, type SortBy, type TableView, changedChoices, loadView, nextSort, saveView, withoutLostSort } from './tableView';
import { TABLE_PARAMS, sortInAddress, writeSort } from './run/tableAddress';
import { FilterDrawer } from './run/FilterDrawer';
import { usePayrollTranslation } from './usePayrollTranslation';

// The tools above the run's table (T-0201): filters, columns and their order, sorting.

/** The view of the signed-in person; every change is remembered at once. */
export function useTableView() {
  const session = useOptionalSession()?.state;
  const who = session?.status === 'signed-in' ? session.session.membership_id : undefined;
  // A link with an order shows that order; it is remembered only once the reader changes something.
  const [view, setView] = useState(() => {
    const own = loadView(who);
    const asked = sortInAddress(window.location.search);
    return asked ? withoutLostSort({ ...own, sort: asked }) : own;
  });
  // The remembered order stands in the address too: a link sent from here shows the same order.
  const [atFirst] = useState(view.sort);
  useEffect(() => {
    personalParams(TABLE_PARAMS);
    writeSort(atFirst);
  }, [atFirst]);
  return {
    who,
    view,
    change(next: TableView) {
      setView(next);
      saveView(who, next);
      writeSort(next.sort);
    },
  };
}

/** The name of a column as the button that sorts by it. `aria-sort` stands on the cell around it. */
export function SortButton({
  by,
  sort,
  onSort,
  quiet = false,
  children,
}: {
  by: SortBy;
  sort: Sort | null;
  onSort: (next: Sort | null) => void;
  /** Without the arrows until the column is sorted or under the pointer: a table with many heads. They take no room. */
  quiet?: boolean;
  children: ReactNode;
}) {
  const active = sort?.by === by;
  const Icon = !active ? ChevronsUpDownIcon : sort.down ? ArrowDownIcon : ArrowUpIcon;
  return (
    <button
      type="button"
      data-sort={by}
      className={cn(
        'group/sort relative inline-flex min-h-6 cursor-pointer items-center gap-1 rounded-input underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring',
        quiet ? 'text-center font-semibold' : 'text-start font-medium',
      )}
      onClick={() => onSort(nextSort(sort, by))}
    >
      <span>{children}</span>
      <Icon
        className={cn(
          'size-3.5 shrink-0',
          active ? 'text-primary' : quiet ? 'opacity-0 group-hover/sort:opacity-60 group-focus-visible/sort:opacity-60' : 'opacity-60',
          quiet && 'absolute inset-y-0 start-full my-auto',
        )}
        aria-hidden="true"
      />
    </button>
  );
}

export const ariaSort = (sort: Sort | null, by: SortBy) => (sort?.by !== by ? undefined : sort.down ? 'descending' : 'ascending');

/** On a phone the heads of the columns are off the screen: sorting is a choice above the table. */
export function PhoneSort({ sort, offered, labelOf, onSort }: { sort: Sort | null; offered: readonly ColumnId[]; labelOf: (id: ColumnId) => string; onSort: (next: Sort | null) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <div className="flex basis-full items-end gap-2">
      <Field label={t('view.sortBy')} className="min-w-0 grow">
        {(control) => (
          <Select {...control} name="sort" value={sort?.by ?? ''} onChange={({ target }) => onSort(target.value ? nextSort(null, target.value as SortBy) : null)}>
            <option value="">{t('view.byCode')}</option>
            <option value="employee">{t('col.employee')}</option>
            {offered.map((id) => <option key={id} value={id}>{labelOf(id)}</option>)}
          </Select>
        )}
      </Field>
      {sort ? (
        <Button type="button" variant="outline" className="h-11" onClick={() => onSort({ ...sort, down: !sort.down })}>
          {sort.down ? <ArrowDownIcon aria-hidden="true" /> : <ArrowUpIcon aria-hidden="true" />}
          {t(sort.down ? 'view.down' : 'view.up')}
        </Button>
      ) : null}
    </div>
  );
}

/** One of the choices that are on or off: only the changed, only those with warnings, only the doubtful amounts. */
export interface FilterCheck {
  name: string;
  label: string;
  on: boolean;
  set: (on: boolean) => void;
  /** Why it cannot be chosen now. */
  off?: string;
}

/**
 * The tools in one line: filter, `tabs`, and at the end `actions` and what changes the view; what is filtered now stands
 * under them. In the old view the button at the end holds what the approved page has there: more columns, and the
 * differences from the month before.
 */
export function TableTools({
  wide,
  view,
  offered,
  labelOf,
  onView,
  filters,
  options,
  onFilters,
  onClear,
  checks,
  tabs,
  actions,
  onCustomise,
  onDifferences,
}: {
  wide: boolean;
  view: TableView;
  offered: readonly ColumnId[];
  labelOf: (id: ColumnId) => string;
  onView: (next: TableView) => void;
  filters: Filters;
  options: FilterOptions;
  onFilters: (next: Filters) => void;
  /** Everybody of the tab again, the search too; absent where the empty table offers it. */
  onClear?: () => void;
  checks: readonly FilterCheck[];
  tabs?: ReactNode;
  actions?: ReactNode;
  onCustomise: () => void;
  onDifferences: () => void;
}) {
  const { t } = usePayrollTranslation();
  const [filtering, setFiltering] = useState(false);
  const filterButton = useRef<HTMLButtonElement>(null);
  /** The drawer opens once the menu has given the focus back: that is where the focus returns to later. */
  const next = useRef<(() => void) | null>(null);
  const old = view.design === 'old';
  const changed = changedChoices(view);
  const active = [
    ...FILTER_FACTS.flatMap((fact) =>
      (filters[fact] ?? []).map((value) => ({
        key: `${fact}:${value}`,
        label: `${t(`facts.${fact}`)}: ${options[fact]?.find((option) => option.value === value)?.label ?? ''}`,
        remove: () => onFilters({ ...filters, [fact]: filters[fact]?.filter((one) => one !== value) }),
      })),
    ),
    ...checks.filter(({ on }) => on).map(({ name, label, set }) => ({ key: name, label, remove: () => set(false) })),
  ];
  return (
    <>
      <Button ref={filterButton} type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setFiltering(true)}>
        <FunnelIcon aria-hidden="true" />
        {t('view.filter')}
        {active.length > 0 ? <span className="tabular-nums">{`(${active.length})`}</span> : null}
      </Button>
      {wide ? null : <PhoneSort sort={view.sort} offered={offered} labelOf={labelOf} onSort={(sort) => onView({ ...view, sort })} />}
      {tabs}
      <div className="ms-auto flex flex-wrap items-center gap-2 max-md:ms-0">
        {actions}
        {old ? (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button type="button" variant="outline" className="w-(--button-height) px-0 max-md:size-11" aria-label={t('tools.more')} title={t('tools.more')}>
                <EllipsisVerticalIcon aria-hidden="true" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent
              align="end"
              onCloseAutoFocus={() => {
                next.current?.();
                next.current = null;
              }}
            >
              {/* A phone has one column: there is nothing to choose. */}
              {wide ? <DropdownMenuItem onSelect={() => { next.current = onCustomise; }}><Columns3Icon aria-hidden="true" />{t('tools.moreColumns')}</DropdownMenuItem> : null}
              <DropdownMenuItem onSelect={() => { next.current = onDifferences; }}><FileDiffIcon aria-hidden="true" />{t('tools.differences.open')}</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        ) : wide ? (
          <Button type="button" variant="outline" aria-haspopup="dialog" onClick={onCustomise}>
            <SlidersHorizontalIcon aria-hidden="true" />
            {t('runPage.table.customise')}{' '}
            {changed > 0 ? (
              <span className="tabular-nums">
                <span aria-hidden="true">{`(${changed})`}</span>
                <span className="sr-only">{t('tools.customise.changes', { count: changed })}</span>
              </span>
            ) : null}
          </Button>
        ) : null}
      </div>
      {filtering ? <FilterDrawer filters={filters} options={options} onFilters={onFilters} checks={checks} onClose={() => setFiltering(false)} /> : null}
      {active.length > 0 ? (
        <ul aria-label={t('view.active')} className="flex basis-full flex-wrap gap-2">
          {active.map(({ key, label, remove }) => (
            <li key={key}>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="max-w-full max-md:h-11"
                onClick={() => {
                  remove();
                  filterButton.current?.focus();
                }}
              >
                <span className="sr-only">{t('view.remove')}</span> <span className="truncate">{label}</span>
                <XIcon aria-hidden="true" />
              </Button>
            </li>
          ))}
          {onClear ? (
            <li>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="max-md:h-11"
                onClick={() => {
                  onClear();
                  filterButton.current?.focus();
                }}
              >
                {t('view.clear')}
              </Button>
            </li>
          ) : null}
        </ul>
      ) : null}
    </>
  );
}

/** One choice per fact of the employee: the payments of a run (T-0150). */
export function FilterFields({ facts, filters, options, onFilters }: { facts: readonly FilterFact[]; filters: Filters; options: FilterOptions; onFilters: (next: Filters) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <fieldset className="basis-full rounded-card border border-border bg-card p-4">
      <legend className="sr-only">{t('view.filter')}</legend>
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {facts.map((fact) => (
          <Field key={fact} label={t(`facts.${fact}`)}>
            {(control) => (
              <Select {...control} name={`filter-${fact}`} value={filters[fact]?.[0] ?? ''} onChange={({ target }) => onFilters({ ...filters, [fact]: target.value ? [target.value] : undefined })}>
                <option value="">{t('view.all')}</option>
                {(options[fact] ?? []).map(({ value, label }) => <option key={value} value={value}>{label}</option>)}
              </Select>
            )}
          </Field>
        ))}
      </div>
    </fieldset>
  );
}
