import { ArrowDownIcon, ArrowUpIcon, ChevronsUpDownIcon, FunnelIcon, Rows3Icon, SlidersHorizontalIcon, TableIcon, XIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { ColumnPanel } from '@/components/common/ColumnPanel';
import { Button } from '@/components/ui/button';
import { Field, Select } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { useOptionalSession } from '@/modules/auth/session';
import {
  type ColumnId,
  DEFAULT_VIEW,
  type ExtraColumn,
  FILTER_FACTS,
  type FilterFact,
  type FilterOption,
  type Filters,
  type Sort,
  type SortBy,
  type TableLayout,
  type TableView,
  loadView,
  nextSort,
  saveView,
} from './tableView';
import { usePayrollTranslation } from './usePayrollTranslation';

// The tools above the run's table (T-0201): filters, columns and their order, sorting.

/** The view of the signed-in person; every change is remembered at once. */
export function useTableView() {
  const session = useOptionalSession()?.state;
  const who = session?.status === 'signed-in' ? session.session.membership_id : undefined;
  const [view, setView] = useState(() => loadView(who));
  return {
    view,
    change(next: TableView) {
      setView(next);
      saveView(who, next);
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
}

/**
 * The tools in one line: filter, `tabs`, and at the end `actions` and the button that customises the view; the open panel
 * and what is filtered now stand under them.
 */
export function TableTools({
  wide,
  view,
  offered,
  extraOffered,
  labelOf,
  onView,
  filters,
  options,
  onFilters,
  checks,
  tabs,
  actions,
}: {
  wide: boolean;
  view: TableView;
  offered: readonly ColumnId[];
  /** What this run lets the reader add to the grouped table (only what the server sends). */
  extraOffered: readonly ExtraColumn[];
  labelOf: (id: ColumnId) => string;
  onView: (next: TableView) => void;
  filters: Filters;
  /** Null: the server sends no facts to filter by. */
  options: Record<FilterFact, readonly FilterOption[]> | null;
  onFilters: (next: Filters) => void;
  checks: readonly FilterCheck[];
  tabs?: ReactNode;
  actions?: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState<'filters' | 'columns' | null>(null);
  const toggle = (panel: 'filters' | 'columns') => setOpen((prev) => (prev === panel ? null : panel));
  const filterButton = useRef<HTMLButtonElement>(null);
  const old = view.design === 'old';
  const active = [
    ...(options
      ? FILTER_FACTS.filter((fact) => filters[fact]).map((fact) => ({
          key: fact as string,
          label: `${t(`facts.${fact}`)}: ${options[fact].find(({ value }) => value === filters[fact])?.label ?? ''}`,
          remove: () => onFilters({ ...filters, [fact]: undefined }),
        }))
      : []),
    ...checks.filter(({ on }) => on).map(({ name, label, set }) => ({ key: name, label, remove: () => set(false) })),
  ];
  return (
    <>
      <Button ref={filterButton} type="button" variant="outline" className="max-md:h-11" aria-expanded={open === 'filters'} onClick={() => toggle('filters')}>
        <FunnelIcon aria-hidden="true" />
        {t('view.filter')}
        {active.length > 0 ? <span className="tabular-nums">{t('runPage.table.filterCount', { n: active.length })}</span> : null}
      </Button>
      {wide ? null : <PhoneSort sort={view.sort} offered={offered} labelOf={labelOf} onSort={(sort) => onView({ ...view, sort })} />}
      {tabs}
      <div className="ms-auto flex flex-wrap items-center gap-2 max-md:ms-0">
        {actions}
        {wide ? (
          <Button
            type="button"
            variant="outline"
            className={old ? 'w-(--button-height) px-0' : undefined}
            aria-label={old ? t('runPage.table.customise') : undefined}
            title={old ? t('runPage.table.customise') : undefined}
            aria-expanded={open === 'columns'}
            onClick={() => toggle('columns')}
          >
            <SlidersHorizontalIcon aria-hidden="true" />
            {old ? null : t('runPage.table.customise')}
          </Button>
        ) : null}
      </div>
      {open === 'filters' ? (
        <FilterFields filters={filters} options={options} onFilters={onFilters}>
          <div className="flex flex-wrap gap-x-6">
            {checks.map(({ name, label, on, set }) => (
              <CheckboxField key={name} name={name} label={label} checked={on} onChange={set} />
            ))}
          </div>
        </FilterFields>
      ) : null}
      {wide && open === 'columns' ? (
        <div className="flex basis-full flex-col items-start gap-2">
          <LayoutSwitch layout={view.layout} onLayout={(layout) => onView({ ...view, layout })} />
          {view.layout === 'grouped' ? (
            // The items, the totals and the net are the table itself; the reader adds what he wants to read beside them.
            <ColumnPanel
              columns={view.extra}
              offered={extraOffered}
              labelOf={labelOf}
              onChange={(extra, hidden) => onView({ ...view, extra, sort: hidden && view.sort?.by === hidden ? null : view.sort })}
              onReset={() => onView({ ...view, extra: DEFAULT_VIEW.extra })}
            />
          ) : (
            <ColumnPanel
              columns={view.columns}
              offered={offered}
              labelOf={labelOf}
              hiddenGroups={[
                { key: 'allowances', label: t('view.itemsOf.allowances'), has: (id) => id.startsWith('EARNING:') },
                { key: 'deductions', label: t('view.itemsOf.deductions'), has: (id) => id.startsWith('DEDUCTION:') },
              ]}
              // Nobody can see any more what the table is sorted by when that column is hidden.
              onChange={(columns, hidden) => onView({ ...view, columns, sort: hidden && view.sort?.by === hidden ? null : view.sort })}
              onReset={() => onView({ ...view, columns: DEFAULT_VIEW.columns, sort: DEFAULT_VIEW.sort })}
            />
          )}
        </div>
      ) : null}
      {active.length > 0 ? (
        <ul aria-label={t('view.active')} className="flex basis-full flex-wrap gap-2">
          {active.map(({ key, label, remove }) => (
            <li key={key}>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="max-md:h-11"
                onClick={() => {
                  remove();
                  filterButton.current?.focus();
                }}
              >
                <span className="sr-only">{t('view.remove')}</span> {label}
                <XIcon aria-hidden="true" />
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
    </>
  );
}

/** The whole table with every item, or the short one with the totals (T-0235); remembered with the rest of the view. */
function LayoutSwitch({ layout, onLayout }: { layout: TableLayout; onLayout: (next: TableLayout) => void }) {
  const { t } = usePayrollTranslation();
  const choices: ReadonlyArray<{ key: TableLayout; icon: typeof TableIcon }> = [
    { key: 'grouped', icon: TableIcon },
    { key: 'compact', icon: Rows3Icon },
  ];
  return (
    <div role="group" aria-label={t('wide.layout.label')} className="inline-flex rounded-input border border-border p-0.5">
      {choices.map(({ key, icon: Icon }) => (
        <Button
          key={key}
          type="button"
          size="sm"
          variant={layout === key ? 'secondary' : 'ghost'}
          aria-pressed={layout === key}
          onClick={() => onLayout(key)}
        >
          <Icon aria-hidden="true" />
          {t(`wide.layout.${key}`)}
        </Button>
      ))}
    </div>
  );
}

/** One choice per fact of the employee, and `children` under them. Also on the payments of a run (T-0150). */
export function FilterFields({
  filters,
  options,
  onFilters,
  children,
}: {
  filters: Filters;
  /** Null: no facts to choose from. */
  options: Record<FilterFact, readonly FilterOption[]> | null;
  onFilters: (next: Filters) => void;
  children?: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  return (
    <fieldset className="basis-full rounded-card border border-border bg-card p-4">
      <legend className="sr-only">{t('view.filter')}</legend>
      {children ? <div className="not-only:mb-3">{children}</div> : null}
      {options ? <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {FILTER_FACTS.map((fact) => (
          <Field key={fact} label={t(`facts.${fact}`)}>
            {(control) => (
              <Select
                {...control}
                name={`filter-${fact}`}
                value={filters[fact] ?? ''}
                onChange={({ target }) => onFilters(target.value ? { ...filters, [fact]: target.value } : { ...filters, [fact]: undefined })}
              >
                <option value="">{t('view.all')}</option>
                {options[fact].map(({ value, label }) => <option key={value} value={value}>{label}</option>)}
              </Select>
            )}
          </Field>
        ))}
      </div> : null}
    </fieldset>
  );
}
