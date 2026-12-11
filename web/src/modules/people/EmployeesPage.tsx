import { FileUpIcon, PlusIcon, SearchIcon, UsersIcon } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { PEOPLE_PAGE_SIZE, peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import { EMPLOYEE_STATUSES, type EmployeeStatus } from './peopleTypes';
import { EmployeeStatusBadge, Ltr, NotSet, tdClasses, thClasses, useBilingual } from './peopleUi';
import { usePeopleLookups } from './usePeopleLookups';

function EntityName({ id, lookups }: { id: string; lookups: ReturnType<typeof usePeopleLookups> }) {
  const { pick } = useBilingual();
  const entity = lookups.entity(id);
  return entity ? <>{pick(entity.name_ar, entity.name_en)}</> : <NotSet />;
}

interface Filters {
  q: string;
  legal_entity_id: string;
  org_unit_id: string;
  status: '' | EmployeeStatus;
}

const NO_FILTERS: Filters = { q: '', legal_entity_id: '', org_unit_id: '', status: '' };

/** Filters may arrive in the URL (`/people/employees?org_unit_id=…` from the org chart). */
function filtersFromUrl(): Filters {
  const params = new URLSearchParams(window.location.search);
  const status = params.get('status') ?? '';
  return {
    q: params.get('q') ?? '',
    legal_entity_id: params.get('legal_entity_id') ?? '',
    org_unit_id: params.get('org_unit_id') ?? '',
    status: (EMPLOYEE_STATUSES as readonly string[]).includes(status) ? (status as EmployeeStatus) : '',
  };
}

/** `/people/employees` — the employee list (search, filters, pages of 25). */
export function EmployeesPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const { pick, other, otherLang } = useBilingual();

  const [filters, setFilters] = useState<Filters>(filtersFromUrl);
  const [searchText, setSearchText] = useState(filters.q);
  // Cursor paging: the cursors of the pages already visited, so "Previous" goes back without offsets.
  const [cursors, setCursors] = useState<Array<string | undefined>>([undefined]);
  const pageIndex = cursors.length - 1;
  const cursor = cursors[pageIndex];

  const { state, reload } = useApiLoad(
    () => peopleApi.listEmployees(client, { ...filters, status: filters.status || undefined, limit: PEOPLE_PAGE_SIZE, cursor }),
    [client, filters, cursor],
  );
  const lookups = usePeopleLookups();

  function applyFilters(next: Filters) {
    setFilters(next);
    setCursors([undefined]);
    const params = new URLSearchParams(
      Object.entries(next).filter(([, value]) => value !== '') as Array<[string, string]>,
    ).toString();
    navigate(`${PEOPLE_PATHS.employees}${params ? `?${params}` : ''}`, { replace: true });
  }

  function onSearch(event: FormEvent) {
    event.preventDefault();
    applyFilters({ ...filters, q: searchText.trim() });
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
              <Select
                {...control}
                value={filters.legal_entity_id}
                onChange={(event) => applyFilters({ ...filters, legal_entity_id: event.target.value })}
              >
                <option value="">{t('list.all')}</option>
                {lookups.entities.map((entity) => (
                  <option key={entity.id} value={entity.id}>
                    {pick(entity.name_ar, entity.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.orgUnit')}>
            {(control) => (
              <Select
                {...control}
                value={filters.org_unit_id}
                onChange={(event) => applyFilters({ ...filters, org_unit_id: event.target.value })}
              >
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
              <Select
                {...control}
                value={filters.status}
                onChange={(event) => applyFilters({ ...filters, status: event.target.value as Filters['status'] })}
              >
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
        {filtered ? (
          <div>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                setSearchText('');
                applyFilters(NO_FILTERS);
              }}
            >
              {t('list.clear')}
            </Button>
          </div>
        ) : null}
      </section>

      {state.status === 'loading' ? (
        <LoadingState lines={6} />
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
                  <th scope="col" className={thClasses}>
                    {t('list.col.name')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('list.col.code')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('list.col.position')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('list.col.orgUnit')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('list.col.legalEntity')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('list.col.hireDate')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('list.col.status')}
                  </th>
                </tr>
              </thead>
              <tbody>
                {state.data.items.map((employee) => (
                  <tr key={employee.id} className="border-t border-border hover:bg-accent">
                    <th scope="row" className={cn(thClasses, 'font-medium')}>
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
                    <td className={tdClasses}>
                      <Ltr>{employee.employee_code}</Ltr>
                    </td>
                    <td className={tdClasses}>
                      {employee.position_title_ar && employee.position_title_en ? (
                        pick(employee.position_title_ar, employee.position_title_en)
                      ) : (
                        <NotSet />
                      )}
                    </td>
                    <td className={tdClasses}>
                      {employee.org_unit_name_ar && employee.org_unit_name_en ? (
                        pick(employee.org_unit_name_ar, employee.org_unit_name_en)
                      ) : (
                        <NotSet />
                      )}
                    </td>
                    <td className={tdClasses}>
                      <EntityName id={employee.legal_entity_id} lookups={lookups} />
                    </td>
                    <td className={cn(tdClasses, 'whitespace-nowrap')}>{dates.civil(employee.hire_date)}</td>
                    <td className={tdClasses}>
                      <EmployeeStatusBadge status={employee.status} />
                    </td>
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
