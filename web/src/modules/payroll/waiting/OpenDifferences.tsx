import { CircleCheckIcon, HourglassIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { LoadMore, Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS, isMonth } from '../paths';
import { payrollApi } from '../payrollApi';
import { ByHandPart } from '../OutsideRun';
import { Sar, useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type Moved, MoveActions, MovedNotice } from './MoveDifference';
import {
  DIFFERENCE_STATES,
  type DifferenceFilters,
  type OpenDifference,
  type OpenDifferencePage,
  type OpenDifferenceState,
  type OpenDifferenceSum,
  differenceQuery,
  filtersSearch,
  hasFilter,
  monthsOf,
  readDifferenceFilters,
  sideOf,
  stepOf,
} from './waitingModel';
import '@/modules/payroll/words/work';

/** How many, and the two sums: for the employees and against them are never set off against each other. */
export function DifferenceSums({ sum, byHand }: { /** What rows without an amount are called where somebody has to look at them; with nothing else there are no sums then. */ byHand?: string; sum: Pick<OpenDifferenceSum, 'count' | 'to_pay' | 'to_take' | 'without_amount'> & { /** Those whose amount is 0. */ without_effect?: number } }) {
  const { t } = usePayrollTranslation();
  const sides = byHand === undefined || sum.without_amount < sum.count;
  return (
    <dl className="mb-4 flex flex-wrap gap-x-8 gap-y-2 text-sm">
      <div>
        <dt className="text-xs text-muted-foreground">{t('waiting.diff.count')}</dt>
        <dd className="font-semibold tabular-nums">{sum.count}</dd>
      </div>
      {sides ? (
        <>
          <div>
            <dt className="text-xs text-muted-foreground">{t('waiting.diff.toPay')}</dt>
            <dd className="font-semibold"><Sar halalas={sum.to_pay} unit /></dd>
          </div>
          <div>
            <dt className="text-xs text-muted-foreground">{t('waiting.diff.toTake')}</dt>
            <dd className="font-semibold"><Sar halalas={Math.abs(sum.to_take)} unit /></dd>
          </div>
        </>
      ) : null}
      {sum.without_amount > 0 ? (
        <div>
          <dt className="text-xs text-muted-foreground">{byHand ?? t('waiting.diff.withoutAmount')}</dt>
          <dd className="font-semibold tabular-nums">{sum.without_amount}</dd>
        </div>
      ) : null}
      {sum.without_effect ? (
        <div>
          <dt className="text-xs text-muted-foreground">{t('waiting.diff.withoutEffect')}</dt>
          <dd className="font-semibold tabular-nums">{sum.without_effect}</dd>
        </div>
      ) : null}
    </dl>
  );
}

/** One changed day: who, which day, how much and to whom, what it waits for, how long, and the way to the next step. */
export function DifferenceItem({ item, actions }: { item: OpenDifference; actions?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const name = pick(item.employee.full_name_ar, item.employee.full_name_en);
  const { month, runMonth } = monthsOf(item);
  const side = sideOf(item);
  const step = stepOf(item);
  const mayStep = step !== null && step.needs.every((code) => can(code));
  return (
    <li data-difference={item.difference_id} className="grid gap-3 p-4 md:grid-cols-4">
      <p className="text-sm">
        <span className="font-semibold">{name}</span>
        <span className="block text-xs text-muted-foreground">
          <Ltr>{item.employee.employee_code}</Ltr>
        </span>
        {item.left_on ? <span className="block text-xs text-muted-foreground">{t('waiting.diff.left', { date: dates.civil(item.left_on) })}</span> : null}
      </p>
      <div className="flex flex-col gap-1 text-sm md:col-span-3">
        <p className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <span>{t('waiting.diff.day', { date: dates.civil(item.work_date) })}</span>
          {side === 'none' && item.by_hand ? (
            <span className="text-muted-foreground">{t('waiting.diff.nothingInRun')}</span>
          ) : side === 'none' ? (
            <span className="text-muted-foreground">{t(item.state === 'NOT_PRICED' ? 'waiting.diff.notPriced' : 'waiting.diff.noAmount')}</span>
          ) : (
            <span className={side === 'take' ? 'font-semibold text-warning-fg' : 'font-semibold'}>
              {t(side === 'pay' ? 'waiting.diff.forHim' : 'waiting.diff.againstHim')} <Sar halalas={Math.abs(item.amount ?? 0)} unit />
            </span>
          )}
          <ByHandPart amount={item.by_hand} />
        </p>
        <p className="font-medium">
          {t(`waiting.state.${item.state}`, {
            month: month ? monthLabel(month) : '',
            runMonth: runMonth ? monthLabel(runMonth) : '',
            defaultValue: t('waiting.state.other'),
          })}
        </p>
        {item.overtime_waiting_minutes > 0 ? (
          <p className="text-xs text-muted-foreground">{t('waiting.diff.overtimeWaiting', { count: item.overtime_waiting_minutes })}</p>
        ) : null}
        <p className="text-xs text-muted-foreground">{t('waiting.days', { count: item.days_waiting })}</p>
        {mayStep || actions ? (
          <div className="mt-1 flex flex-wrap gap-2">
            {mayStep ? (
              <Button asChild variant="outline" size="sm" className="max-md:h-11">
                <Link href={step.href}>
                  {t(`waiting.step.${step.label}`, { month: month ? monthLabel(month) : '' })} <span className="sr-only">({name})</span>
                </Link>
              </Button>
            ) : null}
            {actions}
          </div>
        ) : null}
      </div>
    </li>
  );
}

function DifferenceList({ items, label, onMoved }: { items: readonly OpenDifference[]; label: string; onMoved?: (moved: Moved) => void }) {
  return (
    <ul aria-label={label} className="divide-y divide-border rounded-card border border-border bg-card">
      {items.map((item) => (
        <DifferenceItem key={item.difference_id} item={item} actions={onMoved ? <MoveActions item={item} onMoved={onMoved} /> : undefined} />
      ))}
    </ul>
  );
}

/** So many on the month page; the rest on the page of all months. */
const ON_MONTH = 10;

/**
 * Month page (fault 1a): attendance differences of earlier months that no locked salary has settled, whatever month
 * they wait for. Nothing when there are none.
 */
export function MonthOpenDifferences({ items, sum }: { items: readonly OpenDifference[]; sum: OpenDifferenceSum | undefined }) {
  const { t } = usePayrollTranslation();
  if (items.length === 0) return null;
  return (
    <section aria-labelledby="month-open-differences" className="mb-6">
      <h3 id="month-open-differences" className="mb-2 flex items-center gap-2 font-semibold">
        <HourglassIcon className="size-5 shrink-0 text-warning-fg" aria-hidden="true" />
        {t('waiting.diff.monthTitle', { count: items.length })}
      </h3>
      <p className="mb-3 text-sm text-muted-foreground">{t('waiting.diff.monthHint')}</p>
      {sum ? <DifferenceSums sum={sum} /> : null}
      <DifferenceList items={items.slice(0, ON_MONTH)} label={t('waiting.diff.monthTitle', { count: items.length })} />
      <p className="mt-3 text-sm">
        <Link href={PAYROLL_PATHS.openDifferences()} className="text-primary underline-offset-4 hover:underline">
          {items.length > ON_MONTH ? t('waiting.diff.allMore', { n: items.length - ON_MONTH }) : t('waiting.diff.all')}
        </Link>
      </p>
    </section>
  );
}

/** `/payroll/open-differences` (fault 1b): one list over all months, with filters in the address and pages. */
export function OpenDifferencesPage() {
  const permissions = usePermissions();
  return permissions.can(PERMISSION.payrollRunRead) ? <AllDifferences /> : <NotFoundPage />;
}

function AllDifferences() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const search = useLocationSearch();
  const filters = readDifferenceFilters(search);
  const entities = useLegalEntities();
  const pick = usePick();
  const query = differenceQuery(filters);
  const list = usePaged((cursor) => payrollApi.openDifferences(client, { ...query, cursor }), [client, search]);
  const set = (change: Partial<DifferenceFilters>) =>
    navigate(`${PAYROLL_PATHS.openDifferences()}${filtersSearch({ ...filters, ...change })}`, { replace: true });
  // The sums of the first page cover every page (the contract).
  const first = list.state.status === 'ready' ? (list.state.data as OpenDifferencePage) : null;
  const person = filters.employee ? list.items[0]?.employee : undefined;
  const [moved, setMoved] = useState<Moved | null>(null);
  return (
    <>
      <PageHeader title={t('waiting.diff.title')} subtitle={t('waiting.diff.subtitle')} />
      <p className="mb-4 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('run.back')}
        </Link>
      </p>
      <MovedNotice moved={moved} />
      {filters.employee ? (
        <InlineMessage tone="info" className="mb-4">
          {person ? t('waiting.diff.ofPerson', { name: pick(person.full_name_ar, person.full_name_en) }) : t('waiting.diff.ofOnePerson')}{' '}
          <Link href={PAYROLL_PATHS.openDifferences()} className="font-medium underline underline-offset-4">
            {t('waiting.showAll')}
          </Link>
        </InlineMessage>
      ) : null}
      <div className="mb-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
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
        <Field label={t('waiting.diff.monthOfDay')}>
          {(control) => (
            <Input {...control} type="month" name="month" value={filters.month} onChange={({ target }) => (target.value === '' || isMonth(target.value) ? set({ month: target.value }) : undefined)} />
          )}
        </Field>
        <Field label={t('waiting.diff.stateFilter')}>
          {(control) => (
            <Select {...control} name="state" value={filters.state} onChange={({ target }) => set({ state: target.value as OpenDifferenceState | '' })}>
              <option value="">{t('waiting.diff.allStates')}</option>
              {DIFFERENCE_STATES.map((state) => <option key={state} value={state}>{t(`waiting.short.${state}`)}</option>)}
            </Select>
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
          title={hasFilter(filters) ? t('waiting.diff.noneFoundTitle') : t('waiting.diff.emptyTitle')}
          description={hasFilter(filters) ? t('waiting.noneFound') : t('waiting.diff.empty')}
        />
      ) : (
        <>
          {first ? <DifferenceSums sum={first.sum} /> : null}
          <DifferenceList
            items={list.items}
            label={t('waiting.diff.title')}
            onMoved={(next) => {
              setMoved(next);
              list.reload();
            }}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}

/** Name or code; searched on Enter or on leaving the field, not on every letter. */
export function NameFilter({ value, onSearch }: { value: string; onSearch: (q: string) => void }) {
  const { t } = usePayrollTranslation();
  const [typed, setTyped] = useState(value);
  const send = () => (typed.trim() !== value ? onSearch(typed.trim()) : undefined);
  return (
    <Field label={t('waiting.name')} hint={t('waiting.nameHint')}>
      {(control) => (
        <Input
          {...control}
          type="search"
          name="q"
          maxLength={100}
          autoComplete="off"
          value={typed}
          onChange={({ target }) => setTyped(target.value)}
          onBlur={send}
          onKeyDown={(event) => {
            if (event.key === 'Enter') send();
          }}
        />
      )}
    </Field>
  );
}
