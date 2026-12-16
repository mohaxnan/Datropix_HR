import { ArrowDownIcon, ArrowUpIcon, ChevronLeftIcon, ChevronRightIcon, ChevronsUpDownIcon, Columns3Icon, ListFilterIcon, XIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Select } from '@/components/ui/field';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { useOptionalSession } from '@/modules/auth/session';
import {
  type ColumnId,
  DEFAULT_VIEW,
  FILTER_FACTS,
  type FilterFact,
  type FilterOption,
  type Filters,
  type Sort,
  type SortBy,
  type TableView,
  isItemColumn,
  loadView,
  movedColumn,
  nextSort,
  saveView,
  withColumn,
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
export function SortButton({ by, sort, onSort, children }: { by: SortBy; sort: Sort | null; onSort: (next: Sort | null) => void; children: ReactNode }) {
  const active = sort?.by === by;
  const Icon = !active ? ChevronsUpDownIcon : sort.down ? ArrowDownIcon : ArrowUpIcon;
  return (
    <button
      type="button"
      data-sort={by}
      className="inline-flex min-h-6 cursor-pointer items-center gap-1 rounded-input text-start font-medium underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
      onClick={() => onSort(nextSort(sort, by))}
    >
      <span>{children}</span>
      <Icon className={active ? 'size-3.5 shrink-0 text-primary' : 'size-3.5 shrink-0 opacity-60'} aria-hidden="true" />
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

/** The two buttons, the open panel under them, and what is filtered now. */
export function TableTools({
  wide,
  view,
  offered,
  labelOf,
  onView,
  filters,
  options,
  onFilters,
}: {
  wide: boolean;
  view: TableView;
  offered: readonly ColumnId[];
  labelOf: (id: ColumnId) => string;
  onView: (next: TableView) => void;
  filters: Filters;
  /** Null: the server sends nothing to filter by. */
  options: Record<FilterFact, readonly FilterOption[]> | null;
  onFilters: (next: Filters) => void;
}) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState<'filters' | 'columns' | null>(null);
  const toggle = (panel: 'filters' | 'columns') => setOpen((prev) => (prev === panel ? null : panel));
  const filterButton = useRef<HTMLButtonElement>(null);
  const active = FILTER_FACTS.filter((fact) => filters[fact]);
  const without = (fact: FilterFact): Filters => ({ ...filters, [fact]: undefined });
  return (
    <>
      {options ? (
        <Button ref={filterButton} type="button" variant="outline" className="max-md:h-11" aria-expanded={open === 'filters'} onClick={() => toggle('filters')}>
          <ListFilterIcon aria-hidden="true" />
          {t('view.filter')}
        </Button>
      ) : null}
      {wide ? (
        <Button type="button" variant="outline" aria-expanded={open === 'columns'} onClick={() => toggle('columns')}>
          <Columns3Icon aria-hidden="true" />
          {t('facts.choose')}
        </Button>
      ) : (
        <PhoneSort sort={view.sort} offered={offered} labelOf={labelOf} onSort={(sort) => onView({ ...view, sort })} />
      )}
      {open === 'filters' && options ? (
        <fieldset className="basis-full rounded-card border border-border bg-card p-4">
          <legend className="sr-only">{t('view.filter')}</legend>
          <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
            {FILTER_FACTS.map((fact) => (
              <Field key={fact} label={t(`facts.${fact}`)}>
                {(control) => (
                  <Select
                    {...control}
                    name={`filter-${fact}`}
                    value={filters[fact] ?? ''}
                    onChange={({ target }) => onFilters(target.value ? { ...filters, [fact]: target.value } : without(fact))}
                  >
                    <option value="">{t('view.all')}</option>
                    {options[fact].map(({ value, label }) => <option key={value} value={value}>{label}</option>)}
                  </Select>
                )}
              </Field>
            ))}
          </div>
        </fieldset>
      ) : null}
      {wide && open === 'columns' ? <ColumnPanel view={view} offered={offered} labelOf={labelOf} onView={onView} /> : null}
      {options && active.length > 0 ? (
        <ul aria-label={t('view.active')} className="flex basis-full flex-wrap gap-2">
          {active.map((fact) => (
            <li key={fact}>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="max-md:h-11"
                onClick={() => {
                  onFilters(without(fact));
                  filterButton.current?.focus();
                }}
              >
                <span className="sr-only">{t('view.remove')}</span>{' '}
                {t(`facts.${fact}`)}: {options[fact].find(({ value }) => value === filters[fact])?.label}
                <XIcon aria-hidden="true" />
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
    </>
  );
}

/** The shown columns in the order of the table, each with its two arrows, and below them the hidden ones. */
function ColumnPanel({ view, offered, labelOf, onView }: { view: TableView; offered: readonly ColumnId[]; labelOf: (id: ColumnId) => string; onView: (next: TableView) => void }) {
  const { t } = usePayrollTranslation();
  const ref = useRef<HTMLFieldSetElement>(null);
  const [said, setSaid] = useState('');
  /** What was pressed moves to another place in the page: the focus follows it. */
  const [follow, setFollow] = useState<{ id: ColumnId; part: 'box' | 'earlier' | 'later' } | null>(null);
  useEffect(() => {
    if (!follow) return;
    const place = ref.current?.querySelector(`[data-column="${follow.id}"]`);
    const part = follow.part === 'box' ? null : place?.querySelector<HTMLElement>(`[data-move="${follow.part}"]:not(:disabled)`);
    (part ?? place?.querySelector<HTMLElement>('input'))?.focus();
  }, [follow]);

  const shown = view.columns.filter((id) => offered.includes(id));
  const hidden = offered.filter((id) => !shown.includes(id));
  const groups = [
    { key: 'columns', label: t('view.hidden'), ids: hidden.filter((id) => !isItemColumn(id)) },
    { key: 'allowances', label: t('view.itemsOf.allowances'), ids: hidden.filter((id) => id.startsWith('EARNING:')) },
    { key: 'deductions', label: t('view.itemsOf.deductions'), ids: hidden.filter((id) => id.startsWith('DEDUCTION:')) },
  ].filter(({ ids }) => ids.length > 0);

  function set(id: ColumnId, on: boolean) {
    const columns = withColumn(view.columns, id, on, offered);
    // Nobody can see any more what the table is sorted by.
    onView({ columns, sort: !on && view.sort?.by === id ? null : view.sort });
    setSaid(t(on ? 'view.shownNow' : 'view.hiddenNow', { name: labelOf(id) }));
    setFollow({ id, part: 'box' });
  }
  function move(id: ColumnId, step: 1 | -1) {
    const columns = movedColumn(view.columns, id, step, offered);
    onView({ ...view, columns });
    setSaid(t('view.movedTo', { name: labelOf(id), n: columns.filter((one) => offered.includes(one)).indexOf(id) + 1, of: shown.length }));
    setFollow({ id, part: step === 1 ? 'later' : 'earlier' });
  }
  const box = (id: ColumnId, on: boolean) => <CheckboxField name={`column-${id}`} label={labelOf(id)} checked={on} onChange={(next) => set(id, next)} />;

  return (
    <fieldset ref={ref} className="basis-full rounded-card border border-border bg-card p-4 text-sm">
      <legend className="sr-only">{t('facts.choose')}</legend>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-muted-foreground">{t('view.columnsHint')}</p>
        <Button type="button" variant="ghost" size="sm" onClick={() => { onView(DEFAULT_VIEW); setSaid(t('view.isReset')); }}>
          {t('view.reset')}
        </Button>
      </div>
      <ol aria-label={t('view.shown')} className="mt-2 flex flex-wrap gap-2">
        {shown.map((id, index) => (
          <li key={id} data-column={id} className="flex items-center gap-1 rounded-input border border-border ps-3 pe-1">
            {box(id, true)}
            <Button type="button" variant="ghost" size="icon" data-move="earlier" disabled={index === 0} aria-label={t('view.earlier', { name: labelOf(id) })} onClick={() => move(id, -1)}>
              <ChevronLeftIcon className="rtl:rotate-180" aria-hidden="true" />
            </Button>
            <Button type="button" variant="ghost" size="icon" data-move="later" disabled={index === shown.length - 1} aria-label={t('view.later', { name: labelOf(id) })} onClick={() => move(id, 1)}>
              <ChevronRightIcon className="rtl:rotate-180" aria-hidden="true" />
            </Button>
          </li>
        ))}
      </ol>
      {groups.map(({ key, label, ids }) => (
        <div key={key} role="group" aria-label={label} className="mt-3">
          <p className="font-medium text-muted-foreground" aria-hidden="true">{label}</p>
          <div className="flex flex-wrap gap-x-6">
            {ids.map((id) => <div key={id} data-column={id}>{box(id, false)}</div>)}
          </div>
        </div>
      ))}
      <p role="status" className="sr-only">{said}</p>
    </fieldset>
  );
}
