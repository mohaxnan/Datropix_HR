import { CircleCheckIcon } from 'lucide-react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { LoadMore, Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS, isMonth } from '../paths';
import { payrollApi } from '../payrollApi';
import { Sar, useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { NameFilter } from './OpenDifferences';
import { type OpenSalary, type OpenSalaryPage, type OpenSalaryStatus, SALARY_STATUSES, type SalaryFilters, filtersSearch, hasFilter, readSalaryFilters, salaryQuery } from './waitingModel';

/**
 * On the payroll page: how much money waits, each count leading to its list (faults 1b and 3). A list the reader may
 * not read, or that is empty, says nothing; one that failed says so without a number.
 */
export function WaitingMoneyLines() {
  const { can } = usePermissions();
  if (!can(PERMISSION.payrollRunRead)) return null;
  return (
    <>
      <DifferencesLine />
      <SalariesLine />
    </>
  );
}

const ONE = { limit: 1 };

function DifferencesLine() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => payrollApi.openDifferences(client, ONE), [client]);
  const count = state.status === 'ready' ? state.data.sum.count : null;
  if (state.status === 'loading' || (state.status === 'failed' && state.failure.kind === 'denied') || count === 0) return null;
  return (
    <InlineMessage tone="warning" className="mb-3">
      <Link href={PAYROLL_PATHS.openDifferences()} className="font-medium underline underline-offset-4">
        {count === null ? t('waiting.diff.lineUnknown') : t('waiting.diff.line', { count })}
      </Link>
    </InlineMessage>
  );
}

function SalariesLine() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => payrollApi.openSalaries(client, ONE), [client]);
  const page = state.status === 'ready' ? state.data : null;
  // Carried ones are not paid either: counted here, never in the due sum.
  const count = page ? page.due.salaries + page.not_received.salaries + page.carried.salaries : null;
  if (state.status === 'loading' || (state.status === 'failed' && state.failure.kind === 'denied') || count === 0) return null;
  return (
    <InlineMessage tone="warning" className="mb-3">
      <Link href={PAYROLL_PATHS.openSalaries} className="font-medium underline underline-offset-4">
        {count === null ? t('waiting.pay.lineUnknown') : t('waiting.pay.line', { count })}
      </Link>
    </InlineMessage>
  );
}

/** `/payroll/open-payments` (fault 3): who is still due over all locked months; a row opens the payments page of its run. */
export function OpenSalariesPage() {
  const permissions = usePermissions();
  return permissions.can(PERMISSION.payrollRunRead) ? <AllSalaries /> : <NotFoundPage />;
}

function AllSalaries() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const search = useLocationSearch();
  const filters = readSalaryFilters(search);
  const entities = useLegalEntities();
  const query = salaryQuery(filters);
  const list = usePaged((cursor) => payrollApi.openSalaries(client, { ...query, cursor }), [client, search]);
  const set = (change: Partial<SalaryFilters>) =>
    navigate(`${PAYROLL_PATHS.openSalaries}${filtersSearch({ ...filters, ...change }, { minDays: 'min_days' })}`, { replace: true });
  // The sums of the first page cover every page (the contract).
  const first = list.state.status === 'ready' ? (list.state.data as OpenSalaryPage) : null;
  return (
    <>
      <PageHeader title={t('waiting.pay.title')} subtitle={t('waiting.pay.subtitle')} />
      <p className="mb-4 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('run.back')}
        </Link>
      </p>
      <div className="mb-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
        {entities.list.length > 1 ? (
          <Field label={t('runs.entity')}>
            {(control) => (
              <Select {...control} name="entity" value={filters.entity} onChange={({ target }) => set({ entity: target.value })}>
                <option value="">{t('runs.allEntities')}</option>
                {entities.list.map(({ id }) => <option key={id} value={id}>{entities.name(id)}</option>)}
              </Select>
            )}
          </Field>
        ) : null}
        <Field label={t('runs.month')}>
          {(control) => (
            <Input {...control} type="month" name="month" value={filters.month} onChange={({ target }) => (target.value === '' || isMonth(target.value) ? set({ month: target.value }) : undefined)} />
          )}
        </Field>
        <Field label={t('waiting.pay.statusFilter')}>
          {(control) => (
            <Select {...control} name="status" value={filters.status} onChange={({ target }) => set({ status: target.value as OpenSalaryStatus | '' })}>
              <option value="">{t('waiting.pay.allStatuses')}</option>
              {SALARY_STATUSES.map((status) => <option key={status} value={status}>{t(`waiting.pay.status.${status}`)}</option>)}
            </Select>
          )}
        </Field>
        <Field label={t('waiting.pay.minDays')}>
          {(control) => (
            <Input
              {...control}
              name="min_days"
              inputMode="numeric"
              dir="ltr"
              autoComplete="off"
              maxLength={4}
              value={filters.minDays}
              onChange={({ target }) => {
                const typed = toLatinDigits(target.value).trim();
                if (/^\d{0,4}$/.test(typed)) set({ minDays: typed });
              }}
            />
          )}
        </Field>
        <NameFilter value={filters.q} onSearch={(q) => set({ q })} />
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState
          icon={CircleCheckIcon}
          title={hasFilter(filters) ? t('waiting.pay.noneFoundTitle') : t('waiting.pay.emptyTitle')}
          description={hasFilter(filters) ? t('waiting.noneFound') : t('waiting.pay.empty')}
        />
      ) : (
        <>
          {first ? <SalarySums page={first} /> : null}
          <ul aria-label={t('waiting.pay.title')} className="divide-y divide-border rounded-card border border-border bg-card">
            {list.items.map((item) => (
              <SalaryItem key={item.payslip_id} item={item} />
            ))}
          </ul>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}

/** Not paid yet, and "nothing arrived", each with its own sum: the employee has the money in neither case. */
function SalarySums({ page }: { page: OpenSalaryPage }) {
  const { t } = usePayrollTranslation();
  return (
    <dl className="mb-4 flex flex-wrap gap-x-8 gap-y-2 text-sm">
      <div>
        <dt className="text-xs text-muted-foreground">{t('waiting.pay.due', { count: page.due.salaries })}</dt>
        <dd className="font-semibold"><Sar halalas={page.due.amount} unit /></dd>
      </div>
      {page.not_received.salaries > 0 ? (
        <div>
          <dt className="text-xs text-muted-foreground">{t('waiting.pay.notReceived', { count: page.not_received.salaries })}</dt>
          <dd className="font-semibold"><Sar halalas={page.not_received.amount} unit /></dd>
        </div>
      ) : null}
      {page.carried.salaries > 0 ? (
        <div>
          <dt className="text-xs text-muted-foreground">{t('waiting.pay.carried', { count: page.carried.salaries })}</dt>
          <dd className="font-semibold"><Sar halalas={page.carried.amount} unit /></dd>
        </div>
      ) : null}
      <div>
        <dt className="text-xs text-muted-foreground">{t('waiting.pay.peopleLabel')}</dt>
        <dd className="font-semibold">{t('waiting.people', { count: page.people })}</dd>
      </div>
    </dl>
  );
}

function SalaryItem({ item }: { item: OpenSalary }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const name = pick(item.employee.full_name_ar ?? '', item.employee.full_name_en ?? '') || t('common.unknownEmployee');
  return (
    <li className="grid gap-2 p-4 sm:grid-cols-4">
      <p className="text-sm">
        <span className="font-semibold">{name}</span>
        <span className="block text-xs text-muted-foreground">
          <Ltr>{item.employee.employee_code}</Ltr>
        </span>
      </p>
      <div className="flex flex-col gap-1 text-sm sm:col-span-3">
        <p className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <Link href={PAYROLL_PATHS.payments(item.run_id)} className="font-medium text-primary underline-offset-4 hover:underline max-md:inline-flex max-md:min-h-11 max-md:items-center">
            {t('waiting.pay.salaryOf', { month: monthLabel(item.month) })} <span className="sr-only">({name})</span>
          </Link>
          <span className="font-semibold"><Sar halalas={item.amount} unit /></span>
        </p>
        <p className={item.status === 'NOT_RECEIVED' ? 'font-medium text-warning-fg' : 'font-medium'}>
          {item.status === 'CARRIED'
            ? item.with_month
              ? t('waiting.pay.withMonth', { month: monthLabel(item.with_month) })
              : t('waiting.pay.withNext')
            : t(`waiting.pay.status.${item.status}`)}
        </p>
        <p className="text-xs text-muted-foreground">{t('waiting.days', { count: item.days_waiting })}</p>
        {item.is_own ? <p className="text-xs text-muted-foreground">{t('waiting.pay.own')}</p> : null}
      </div>
    </li>
  );
}
