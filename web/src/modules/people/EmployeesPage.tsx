import { Columns3Icon, DownloadIcon, FileUpIcon, ListFilterIcon, PlusIcon, SearchIcon, UsersIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link, navigate } from '@/app/router';
import { ColumnPanel } from '@/components/common/ColumnPanel';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useOptionalSession } from '@/modules/auth/session';
import { saveBlob } from '@/modules/letters/lettersModel';
import { DraftsLine } from './drafts/DraftsLine';
import { MoreEmployeeFilters } from './EmployeeFilterFields';
import { FieldConditions } from './fields/FieldConditions';
import { useFieldDefinitions } from './fields/fieldDefinitions';
import {
  type CustomField,
  conditionsFromText,
  COLUMNS_MAX,
  capFieldColumns,
  customColumnsParam,
  fieldColumn,
  fieldIdOf,
  isFieldColumn,
  listedFields,
  refusedListFields,
  valueText,
} from './fields/fieldsModel';
import { useValueWords } from './fields/EmployeeFieldsTab';
import {
  DEFAULT_COLUMNS,
  type EmployeeFilters,
  LIST_COLUMNS,
  MORE_FILTERS,
  NO_FILTERS,
  type ShownColumn,
  activeFilters,
  fileColumns,
  filtersFromUrl,
  loadColumns,
  saveColumns,
} from './listModel';
import { nationalityName } from './nationalities';
import { PEOPLE_PAGE_SIZE, peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import { EMPLOYEE_STATUSES, type EmployeeSummary } from './peopleTypes';
import { EmployeeStatusBadge, Ltr, NotSet, tdClasses, thClasses, useBilingual } from './peopleUi';
import { usePeopleLookups } from './usePeopleLookups';

/** The columns of the signed-in person in this company; every change is remembered at once. */
function useListColumns() {
  const session = useOptionalSession()?.state;
  const who = session?.status === 'signed-in' ? session.session.membership_id : undefined;
  const [columns, setColumns] = useState(() => loadColumns(who));
  return {
    columns,
    change(next: readonly ShownColumn[]) {
      setColumns(next);
      saveColumns(who, next);
    },
  };
}

/** One cell of a row as text or badge; null = not recorded. */
function useCell(lookups: ReturnType<typeof usePeopleLookups>, fields: readonly CustomField[]) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const words = useValueWords();
  const { pick, locale } = useBilingual();
  const name = (ar: string | null | undefined, en: string | null | undefined) => (ar || en ? pick(ar || en!, en || ar!) : null);
  return (employee: EmployeeSummary, column: ShownColumn): ReactNode => {
    if (isFieldColumn(column)) {
      const id = fieldIdOf(column);
      const field = fields.find((one) => one.id === id);
      const value = employee.custom_values?.find((one) => one.field_id === id)?.value;
      const text = field ? valueText(field, value, words) : null;
      return text === null ? null : field?.field_type === 'NUMBER' ? <Ltr>{text}</Ltr> : <bdi>{text}</bdi>;
    }
    switch (column) {
      case 'EMPLOYEE_CODE':
        return (
          <span className="whitespace-nowrap">
            <Ltr>{employee.employee_code}</Ltr>
          </span>
        );
      case 'POSITION':
        return name(employee.position_title_ar, employee.position_title_en);
      case 'ORG_UNIT':
        return name(employee.org_unit_name_ar, employee.org_unit_name_en);
      case 'LEGAL_ENTITY': {
        const entity = lookups.entity(employee.legal_entity_id);
        return entity ? pick(entity.name_ar, entity.name_en) : null;
      }
      case 'MANAGER':
        return name(employee.manager_name_ar, employee.manager_name_en);
      case 'WORK_LOCATION':
        return name(employee.work_location_name_ar, employee.work_location_name_en);
      case 'NATIONALITY':
        return nationalityName(employee.nationality, locale);
      case 'GENDER':
        return t(`gender.${employee.gender}`);
      case 'HIRE_DATE':
        return <span className="whitespace-nowrap">{dates.civil(employee.hire_date)}</span>;
      case 'END_DATE':
        return employee.end_date ? <span className="whitespace-nowrap">{dates.civil(employee.end_date)}</span> : null;
      case 'CONTRACT_TYPE':
        return employee.contract_type ? t(`contractType.${employee.contract_type}`) : null;
      case 'CONTRACT_END':
        return employee.contract_end_date ? <span className="whitespace-nowrap">{dates.civil(employee.contract_end_date)}</span> : null;
      case 'WORK_EMAIL':
        return employee.work_email ? <bdi dir="ltr">{employee.work_email}</bdi> : null;
      case 'STATUS':
        return <EmployeeStatusBadge status={employee.status} />;
    }
  };
}

/** `/people/employees` — the employee list: whom to show, which columns, and the same as an Excel file (pages of 25). */
export function EmployeesPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick, other, otherLang } = useBilingual();

  const [filters, setFilters] = useState<EmployeeFilters>(() => filtersFromUrl(window.location.search));
  const [searchText, setSearchText] = useState(filters.q);
  const conditionCount = conditionsFromText(filters.custom_filters).length;
  const moreCount = MORE_FILTERS.filter((key) => filters[key] !== '').length + conditionCount;
  const [moreOpen, setMoreOpen] = useState(moreCount > 0);
  /** Clearing empties the fields of the panel too. */
  const [cleared, setCleared] = useState(0);
  const { columns, change: setColumns } = useListColumns();
  const [choosing, setChoosing] = useState(false);
  // Cursor paging: the cursors of the pages already visited, so "Previous" goes back without offsets.
  const [cursors, setCursors] = useState<Array<string | undefined>>([undefined]);
  const pageIndex = cursors.length - 1;
  const cursor = cursors[pageIndex];

  // The company's own fields (T-0238) this reader may see: offered as columns and conditions.
  // Read once per session with the other lookups (q577-3), not on every visit of the list.
  const { state: fieldsState } = useFieldDefinitions();
  const fields = fieldsState.status === 'ready' ? listedFields(fieldsState.data.items, can) : [];
  const offered: readonly ShownColumn[] = [...LIST_COLUMNS, ...fields.map((field) => fieldColumn(field.id))];
  // At most COLUMNS_MAX field columns travel to the server: the picker stops there and an older choice is cut (q577-1).
  const usable = capFieldColumns(columns, offered);
  const shown = usable.filter((column) => offered.includes(column));
  const customColumns = customColumnsParam(columns, offered);

  const { state, reload } = useApiLoad(
    () =>
      peopleApi.listEmployees(client, {
        ...activeFilters(filters),
        custom_columns: customColumns || undefined,
        limit: PEOPLE_PAGE_SIZE,
        cursor,
      }),
    [client, filters, customColumns, cursor],
  );
  const lookups = usePeopleLookups();
  const cell = useCell(lookups, fields);
  const labelOf = (column: ShownColumn) => {
    if (!isFieldColumn(column)) return t(`list.col.${column}`);
    const field = fields.find((one) => one.id === fieldIdOf(column));
    return field ? pick(field.label_ar, field.label_en) : '';
  };
  const refused = state.status === 'failed' ? refusedListFields(state.failure, Boolean(filters.custom_filters || customColumns)) : null;
  /** Takes away what the list was refused for: the conditions and the columns of the company's fields. */
  function dropFields() {
    setColumns(columns.filter((column) => !isFieldColumn(column)));
    setCleared((n) => n + 1);
    applyFilters({ ...filters, custom_filters: '' });
  }

  function applyFilters(next: EmployeeFilters) {
    setFilters(next);
    setCursors([undefined]);
    const params = new URLSearchParams(activeFilters(next)).toString();
    navigate(`${PEOPLE_PATHS.employees}${params ? `?${params}` : ''}`, { replace: true });
  }
  const change = (part: Partial<EmployeeFilters>) => applyFilters({ ...filters, ...part });

  function onSearch(event: FormEvent) {
    event.preventDefault();
    change({ q: searchText.trim() });
  }

  const filtered = Object.values(filters).some((value) => value !== '');
  const addButton = can(PERMISSION.employeeWrite) ? (
    <>
      <Button asChild variant="outline">
        <Link href={PEOPLE_PATHS.importJisr}>
          <FileUpIcon aria-hidden="true" />
          {t('list.import')}
        </Link>
      </Button>
      <Button asChild>
        <Link href={PEOPLE_PATHS.newEmployee}>
          <PlusIcon aria-hidden="true" />
          {t('list.add')}
        </Link>
      </Button>
    </>
  ) : null;

  return (
    <>
      <PageHeader title={t('list.title')} subtitle={t('list.subtitle')} actions={addButton} />
      {can(PERMISSION.employeeWrite) ? <DraftsLine /> : null}

      <section aria-label={t('list.filters')} className="mb-6 flex flex-col gap-4">
        <form role="search" onSubmit={onSearch} className="flex flex-wrap items-end gap-3">
          <Field label={t('list.search')} className="min-w-64 flex-1">
            {(control) => (
              <Input
                {...control}
                type="search"
                value={searchText}
                placeholder={t('list.searchPlaceholder')}
                onChange={(event) => setSearchText(event.target.value)}
              />
            )}
          </Field>
          <Button type="submit" variant="outline">
            <SearchIcon aria-hidden="true" />
            {t('list.search')}
          </Button>
        </form>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <Field label={t('list.legalEntity')}>
            {(control) => (
              <Select {...control} value={filters.legal_entity_id} onChange={(event) => change({ legal_entity_id: event.target.value })}>
                <option value="">{t('list.all')}</option>
                {lookups.entities.map((entity) => (
                  <option key={entity.id} value={entity.id}>
                    {pick(entity.name_ar, entity.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.orgUnit')} hint={filters.org_unit_id ? t('list.orgUnitHint') : undefined}>
            {(control) => (
              <Select {...control} value={filters.org_unit_id} onChange={(event) => change({ org_unit_id: event.target.value })}>
                <option value="">{t('list.all')}</option>
                {lookups.units.map((unit) => (
                  <option key={unit.id} value={unit.id}>
                    {pick(unit.name_ar, unit.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.status')}>
            {(control) => (
              <Select {...control} value={filters.status} onChange={(event) => change({ status: event.target.value as EmployeeFilters['status'] })}>
                <option value="">{t('list.all')}</option>
                {EMPLOYEE_STATUSES.map((status) => (
                  <option key={status} value={status}>
                    {t(`status.${status}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" size="sm" className="max-sm:h-11" aria-expanded={moreOpen} onClick={() => setMoreOpen((open) => !open)}>
            <ListFilterIcon aria-hidden="true" />
            {moreCount > 0 ? t('list.moreActive', { n: moreCount }) : t('list.more')}
          </Button>
          {filtered ? (
            <Button
              variant="ghost"
              size="sm"
              className="max-sm:h-11"
              onClick={() => {
                setSearchText('');
                setCleared((n) => n + 1);
                applyFilters(NO_FILTERS);
              }}
            >
              {t('list.clear')}
            </Button>
          ) : null}
        </div>
        {moreOpen ? (
          <MoreEmployeeFilters key={cleared} filters={filters} lookups={lookups} onChange={change}>
            {fields.length > 0 || filters.custom_filters ? (
              <FieldConditions fields={fields} applied={filters.custom_filters} onApply={(custom_filters) => change({ custom_filters })} />
            ) : null}
          </MoreEmployeeFilters>
        ) : null}
      </section>

      {state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : refused ? (
        <InlineMessage tone="warning" role="alert" className="flex flex-col items-start gap-3">
          <p>{t(refused === 'personal' ? 'fields.list.personalRefused' : 'fields.list.fieldRefused')}</p>
          <Button type="button" variant="outline" size="sm" onClick={dropFields}>
            {t('fields.list.dropFields')}
          </Button>
        </InlineMessage>
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        filtered ? (
          <EmptyState icon={SearchIcon} title={t('list.noResultsTitle')} description={t('list.noResults')} />
        ) : (
          <EmptyState icon={UsersIcon} title={t('list.emptyTitle')} description={t('list.empty')} action={addButton} />
        )
      ) : (
        <>
          <div className="mb-3 flex flex-wrap items-start gap-2">
            <Button type="button" variant="outline" size="sm" className="max-sm:h-11" aria-expanded={choosing} onClick={() => setChoosing((open) => !open)}>
              <Columns3Icon aria-hidden="true" />
              {t('list.columns')}
            </Button>
            <Download filters={filters} columns={shown} customColumns={customColumns} />
            <p role="status" className="self-center text-sm text-muted-foreground">
              {state.data.page.has_more
                ? t('list.range', { from: pageIndex * PEOPLE_PAGE_SIZE + 1, to: pageIndex * PEOPLE_PAGE_SIZE + state.data.items.length })
                : t('list.total', { count: pageIndex * PEOPLE_PAGE_SIZE + state.data.items.length })}
            </p>
            {choosing ? (
              <ColumnPanel
                columns={usable}
                offered={offered}
                labelOf={labelOf}
                hiddenGroups={[
                  { key: 'fields', label: t('fields.list.group'), has: isFieldColumn, max: COLUMNS_MAX, note: t('fields.list.columnsMax', { n: COLUMNS_MAX }) },
                ]}
                onChange={(next) => setColumns(next)}
                onReset={() => setColumns(DEFAULT_COLUMNS)}
              />
            ) : null}
          </div>
          <div
            className={cn('relative overflow-x-auto rounded-card border border-border', focusRingClasses)}
            role="region"
            aria-label={t('list.caption')}
            tabIndex={0}
          >
            <table className="w-full text-sm">
              <caption className="sr-only">{t('list.caption')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  {/* With many columns the table scrolls sideways: the name stays in view where there is room. */}
                  <th scope="col" className={cn(thClasses, 'min-w-40 bg-muted md:sticky md:start-0')}>
                    {t('list.col.NAME')}
                  </th>
                  {shown.map((column) => (
                    <th key={column} scope="col" className={thClasses}>
                      {labelOf(column)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {state.data.items.map((employee) => (
                  <tr key={employee.id} className="group border-t border-border hover:bg-accent">
                    <th scope="row" className={cn(thClasses, 'bg-background font-medium group-hover:bg-accent md:sticky md:start-0')}>
                      <Link
                        href={PEOPLE_PATHS.employee(employee.id)}
                        className="rounded-input text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        {pick(employee.full_name_ar, employee.full_name_en)}
                      </Link>
                      <bdi lang={otherLang} className="block text-xs font-normal text-muted-foreground">
                        {other(employee.full_name_ar, employee.full_name_en)}
                      </bdi>
                    </th>
                    {shown.map((column) => (
                      <td key={column} className={tdClasses}>
                        {cell(employee, column) ?? <NotSet />}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {pageIndex > 0 || state.data.page.has_more ? (
            <nav aria-label={t('list.pagination')} className="mt-4 flex items-center gap-3">
              <Button variant="outline" disabled={pageIndex === 0} onClick={() => setCursors((c) => c.slice(0, -1))}>
                {t('common.previous')}
              </Button>
              <span className="text-sm text-muted-foreground" aria-live="polite">
                {t('common.pageN', { page: pageIndex + 1 })}
              </span>
              <Button
                variant="outline"
                disabled={!state.data.page.has_more}
                onClick={() => {
                  const next = state.data.page.next_cursor;
                  if (next) setCursors((c) => [...c, next]);
                }}
              >
                {t('common.next')}
              </Button>
            </nav>
          ) : null}
        </>
      )}
    </>
  );
}

/** Everybody the filters find, not only this page, with the columns shown and in their order. */
function Download({ filters, columns, customColumns }: { filters: EmployeeFilters; columns: readonly ShownColumn[]; customColumns: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [busy, setBusy] = useState(false);
  const asked = `${fileColumns(columns)}|${customColumns}`;
  const [result, setResult] = useState<{ of: EmployeeFilters; by: string; failure: ApiFailure | null } | null>(null);
  // A message about another list would be wrong now.
  const shown = result?.of === filters && result.by === asked ? result : null;
  const tooMany = shown?.failure?.details.some((detail) => detail.code === 'TOO_MANY_ROWS');

  async function download() {
    if (busy) return;
    setBusy(true);
    setResult(null);
    const outcome = await callApi<unknown>(() =>
      peopleApi.downloadEmployees(client, { ...activeFilters(filters), custom_columns: customColumns || undefined }, fileColumns(columns)),
    );
    setBusy(false);
    if (outcome.ok) saveBlob(`employees-${today}.xlsx`, outcome.data as Blob);
    setResult({ of: filters, by: asked, failure: outcome.ok ? null : outcome.failure });
  }
  return (
    <>
      <Button type="button" variant="outline" size="sm" className="max-sm:h-11" aria-disabled={busy} aria-describedby="list-download-hint" onClick={() => void download()}>
        <DownloadIcon aria-hidden="true" />
        {t('list.download')}
      </Button>
      <p id="list-download-hint" className="min-w-0 flex-1 basis-60 self-center text-xs text-muted-foreground">
        {t('list.downloadHint')}
        {customColumns ? ` ${t('fields.list.fileAtEnd')}` : null}
      </p>
      <div role="status" className="basis-full text-sm empty:hidden">
        {busy ? t('list.downloading') : shown && !shown.failure ? t('list.downloaded') : null}
      </div>
      {shown?.failure ? (
        <div className="basis-full">
          {tooMany ? (
            <InlineMessage tone="warning" role="alert">
              {t('list.tooMany')}
            </InlineMessage>
          ) : (
            <SaveFailureMessage failure={shown.failure} />
          )}
        </div>
      ) : null}
    </>
  );
}
