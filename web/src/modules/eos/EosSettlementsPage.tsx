import { CalculatorIcon, EyeIcon, FilterIcon, HandCoinsIcon, SearchIcon, TriangleAlertIcon, UserRoundMinusIcon, XIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { instantToCivilDate } from '@datropix/date-utils';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, FilterTabs, LoadMore, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { SortHeader } from '@/modules/people/list/SortHeader';
import { eosApi } from './eosApi';
import type { Settlement, SettlementStatus } from './eosTypes';
import { SheetBadge } from './attendance/SheetBadge';
import { Money, SettlementStatusBadge, TwoDates, moneyClasses, tdClasses, thClasses } from './eosUi';
import { SettlementFiltersPanel } from './list/SettlementFiltersPanel';
import { useSettlementsDownload } from './list/SettlementsDownload';
import { DEFAULT_ORDER, NO_FILTERS, type SettlementFilters, type SettlementOrder, type SettlementSort, nextOrder, panelCount, queryOf, withoutPanel } from './list/settlementFilters';
import { EOS_PATHS } from './paths';
import { PaymentBadge } from './payment/PaymentSection';
import { daysLate, paymentState } from './payment/paymentModel';
import { useEosTranslation } from './useEosTranslation';

type Filter = 'ALL' | SettlementStatus;
const TABS: Filter[] = ['ALL', 'DRAFT', 'PENDING_APPROVAL', 'CONFIRMED', 'CANCELLED'];
/** The longest text the server searches for. */
const SEARCH_MAX = 100;

/** `/eos/settlements` — saved end-of-service settlements: where each stands, whether it is paid, and how much. */
export function EosSettlementsPage() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const [filters, setFilters] = useState<SettlementFilters>(NO_FILTERS);
  const [typed, setTyped] = useState('');
  const [order, setOrder] = useState<SettlementOrder>(DEFAULT_ORDER);
  const [panel, setPanel] = useState(false);
  /** The list changed between two pages and was read from its start again. */
  const [restarted, setRestarted] = useState(false);
  const query = queryOf(filters, order);
  const asked = JSON.stringify(query);
  const list = usePaged((cursor) => eosApi.list(client, { ...query, cursor }), [client, asked]);
  const download = useSettlementsDownload(query);
  const mayManage = can(PERMISSION.eosManage);
  const mayExit = can(PERMISSION.eosExitManage);
  const narrowed = panelCount(filters);
  const filtered = narrowed > 0 || filters.status !== '' || filters.q.trim() !== '';

  function change(next: Partial<SettlementFilters>) {
    setRestarted(false);
    setFilters((now) => ({ ...now, ...next }));
  }

  // Typing a name sends one request.
  useEffect(() => {
    if (typed === filters.q) return;
    const timer = window.setTimeout(() => change({ q: typed }), 300);
    return () => window.clearTimeout(timer);
  }, [typed, filters.q]);

  const { reload, moreFailure } = list;
  // Ordered by employee the place in the list is a person: when he no longer fits, the next page cannot be found.
  const lost = moreFailure?.details.some(({ field, code }) => field === 'cursor' && code === 'INVALID_VALUE') ?? false;
  useEffect(() => {
    if (!lost) return;
    setRestarted(true);
    reload();
  }, [lost, reload]);

  const total = list.state.status === 'ready' ? list.state.data.total : undefined;
  const calculator = (variant: 'default' | 'outline') =>
    mayManage ? (
      <Button asChild variant={variant} className="max-md:h-11">
        <Link href={EOS_PATHS.calculator}>
          <CalculatorIcon aria-hidden="true" />
          {t('list.new')}
        </Link>
      </Button>
    ) : null;

  return (
    <>
      <PageHeader
        title={t('list.title')}
        subtitle={t('list.subtitle')}
        actions={
          <>
            <Button asChild variant="outline" className="max-md:h-11">
              <Link href={EOS_PATHS.sheets}>{t('attendance.sheets.wayIn')}</Link>
            </Button>
            {can(PERMISSION.eosExitRead) ? (
              <Button asChild variant="outline" className="max-md:h-11">
                <Link href={EOS_PATHS.exits}>{t('exit.list.wayIn')}</Link>
              </Button>
            ) : null}
            {calculator(mayExit ? 'outline' : 'default')}
            {mayExit ? (
              <Button asChild className="max-md:h-11">
                <Link href={EOS_PATHS.newExitCase()}>
                  <UserRoundMinusIcon aria-hidden="true" />
                  {t('list.exit')}
                </Link>
              </Button>
            ) : null}
          </>
        }
      />
      <FilterTabs
        label={t('list.filter')}
        tabs={TABS.map((key) => ({ key, label: key === 'ALL' ? t('list.all') : t(`status.${key}`) }))}
        value={filters.status || 'ALL'}
        onChange={(key) => change({ status: key === 'ALL' ? '' : key })}
      />
      <div className="mb-4 flex flex-wrap items-end gap-2">
        <div className="min-w-0 flex-1 basis-60 sm:max-w-sm">
          <Field label={t('exit.list.search')}>{(control) => <Input {...control} type="search" name="q" maxLength={SEARCH_MAX} value={typed} onChange={(event) => setTyped(event.target.value)} />}</Field>
        </div>
        <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setPanel(true)}>
          <FilterIcon aria-hidden="true" />
          {narrowed > 0 ? t('exit.filter.active', { number: narrowed }) : t('exit.filter.title')}
        </Button>
        {narrowed > 0 ? (
          <Button type="button" variant="ghost" className="max-md:h-11" onClick={() => change(withoutPanel(filters))}>
            <XIcon aria-hidden="true" />
            {t('exit.filter.clear')}
          </Button>
        ) : null}
        {can(PERMISSION.eosExport) ? download.button : null}
      </div>
      {download.message}
      {restarted ? (
        <InlineMessage tone="info" role="status" className="mb-2">
          {t('list.restarted')}
        </InlineMessage>
      ) : null}
      <p role="status" className="mb-2 text-sm text-muted-foreground empty:hidden">
        {total !== undefined && total > 0 ? t('list.total', { count: total }) : null}
      </p>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length > 0 ? (
        <>
          <SettlementsTable
            items={list.items}
            order={order}
            onSort={(sort) => {
              setRestarted(false);
              setOrder((now) => nextOrder(now, sort));
            }}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      ) : filtered ? (
        <EmptyState
          icon={SearchIcon}
          title={t('list.emptyFiltered')}
          action={
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                setTyped('');
                change(NO_FILTERS);
              }}
            >
              {t('exit.filter.clear')}
            </Button>
          }
        />
      ) : (
        <EmptyState icon={HandCoinsIcon} title={t('list.emptyTitle')} description={mayManage ? t('list.emptyManage') : t('list.empty')} action={calculator('outline') ?? undefined} />
      )}
      {panel ? (
        <SettlementFiltersPanel
          filters={filters}
          onClose={() => setPanel(false)}
          onApply={(next) => {
            change(next);
            setPanel(false);
          }}
        />
      ) : null}
    </>
  );
}

const COLUMNS: ReadonlyArray<{ key: string; sort: SettlementSort | null; money?: true }> = [
  { key: 'employee', sort: 'EMPLOYEE' },
  { key: 'endDate', sort: 'LAST_WORKING_DAY' },
  { key: 'type', sort: null },
  { key: 'status', sort: null },
  { key: 'created', sort: 'CREATED' },
  { key: 'totalSar', sort: 'NET_AMOUNT', money: true },
];

function SettlementsTable({ items, order, onSort }: { items: readonly Settlement[]; order: SettlementOrder; onSort: (sort: SettlementSort) => void }) {
  const { t } = useEosTranslation();
  const today = useTodayCivilDate();
  const pick = usePick();
  const caption = t('list.caption');
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {COLUMNS.map(({ key, sort, money }) => (
              <SortHeader key={key} label={t(`col.${key}`)} sortLabel={sort === 'EMPLOYEE' ? t('list.byNumber') : undefined} code={sort} order={order} onSort={onSort} className={cn('px-3 whitespace-nowrap', money && 'text-end')} />
            ))}
            <th scope="col" className={thClasses}>
              <span className="sr-only">{t('list.view')}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {items.map((s) => {
            const name = (s.employee && pick(s.employee.full_name_ar, s.employee.full_name_en)) || t('common.unknownEmployee');
            return (
              <tr key={s.id} className="border-t border-border">
                <th scope="row" className={cn(thClasses, 'align-top')}>
                  <Link href={EOS_PATHS.settlement(s.id)} className="text-primary underline-offset-4 hover:underline">
                    {name}
                  </Link>
                  {s.employee ? (
                    <span className="block text-xs text-muted-foreground">
                      <bdi dir="ltr" className="font-mono">{s.employee.employee_code}</bdi>
                    </span>
                  ) : null}
                  {/* On a phone its column is off the screen; read aloud there. */}
                  <span className="block text-xs whitespace-nowrap sm:hidden" aria-hidden="true">
                    {t('list.net')} <Money halalas={s.net_amount} />
                  </span>
                </th>
                <td className={tdClasses}>
                  <TwoDates day={s.last_working_day} />
                </td>
                <td className={tdClasses}>{t(`type.${s.termination_type}`)}</td>
                <td className={tdClasses}>
                  <span className="flex flex-wrap gap-1">
                    <SettlementStatusBadge status={s.status} />
                    <PaymentBadge settlement={s} />
                    {s.attendance_sheet && s.attendance_sheet.state !== 'NOT_ASKED' ? <SheetBadge sheet={s.attendance_sheet} /> : null}
                    {/* Not approved yet, and it should have been paid by now. */}
                    {paymentState(s) === 'none' && daysLate(s, today) > 0 ? (
                      <Badge tone="danger" icon={TriangleAlertIcon}>
                        {t('list.payment.OVERDUE')}
                      </Badge>
                    ) : null}
                  </span>
                </td>
                <td className={tdClasses}>
                  <TwoDates day={instantToCivilDate(s.created_at)} />
                </td>
                <td className={moneyClasses}>
                  <Money halalas={s.net_amount} />
                </td>
                <td className={cn(tdClasses, 'whitespace-nowrap')}>
                  <Link href={EOS_PATHS.settlement(s.id)} aria-label={t('list.viewOf', { name })} title={t('list.view')} className="inline-flex size-6 items-center justify-center text-primary max-md:size-11">
                    <EyeIcon className="size-4" aria-hidden="true" />
                  </Link>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}
