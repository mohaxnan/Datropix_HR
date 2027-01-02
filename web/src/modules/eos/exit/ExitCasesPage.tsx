import { AlertTriangleIcon, UserRoundMinusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, FilterTabs, LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { SettlementStatusBadge, tdClasses, thClasses } from '../eosUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { exitApi } from './exitApi';
import { loadOpenCases, loadPaid } from './exitLists';
import { type ExitCase, dueState } from './exitModel';
import { ExitStatusBadge } from './exitUi';
import { ResignationRequests } from './ResignationRequests';

const VIEWS = ['open', 'cancelled', 'all'] as const;
type View = (typeof VIEWS)[number];
const QUICK = ['all', 'draft', 'underWay', 'thisMonth', 'late'] as const;
type Quick = (typeof QUICK)[number];
type Paid = ReadonlyMap<string, boolean> | null;

const NO_PAYMENTS: ClientResult<Map<string, boolean>> = { data: new Map(), response: new Response() };

/** `/eos/exits`: who is leaving, when, and what is late. */
export function ExitCasesPage() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const mayRead = can(PERMISSION.eosExitRead);
  const maySettlements = can(PERMISSION.eosRead);
  const [view, setView] = useState<View>('open');
  // Whether a confirmed settlement is paid stands in the settlement alone. Not read or not allowed: not known.
  const payments = useApiLoad(() => (mayRead && maySettlements ? loadPaid(client) : Promise.resolve(NO_PAYMENTS)), [client, mayRead, maySettlements]);
  const paid = payments.state.status === 'ready' ? payments.state.data : null;
  if (!mayRead) return <DeniedState />;
  const newButton = can(PERMISSION.eosExitManage) ? (
    <Button asChild className="max-md:h-11">
      <Link href={EOS_PATHS.newExitCase()}>
        <UserRoundMinusIcon aria-hidden="true" />
        {t('exit.list.new')}
      </Link>
    </Button>
  ) : undefined;
  return (
    <>
      {maySettlements ? (
        <Link href={EOS_PATHS.list} className="mb-4 inline-block text-sm text-primary underline-offset-4 hover:underline">
          {t('calc.back')}
        </Link>
      ) : null}
      <PageHeader title={t('exit.list.title')} subtitle={t('exit.list.subtitle')} actions={newButton} />
      <FilterTabs label={t('exit.list.view')} tabs={VIEWS.map((key) => ({ key, label: t(`exit.list.views.${key}`) }))} value={view} onChange={setView} />
      {view === 'open' ? <OpenCases paid={paid} paymentsLoading={payments.state.status === 'loading'} /> : <PagedCases key={view} view={view} paid={paid} />}
      <ResignationRequests />
    </>
  );
}

function OpenCases({ paid, paymentsLoading }: { paid: Paid; paymentsLoading: boolean }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [quick, setQuick] = useState<Quick>('all');
  const load = useApiLoad(() => loadOpenCases(client), [client]);
  // The number of late ones needs the payments: no count is shown that changes a moment later.
  if (load.state.status === 'loading' || paymentsLoading) return <LoadingState lines={6} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  const { items, truncated } = load.state.data;
  const fits: Record<Quick, (c: ExitCase) => boolean> = {
    all: () => true,
    draft: (c) => c.status === 'DRAFT',
    underWay: (c) => c.status === 'IN_PROGRESS',
    thisMonth: (c) => c.last_working_day.slice(0, 7) === today.slice(0, 7),
    late: (c) => dueOf(c, paid) !== null,
  };
  const shown = items.filter(fits[quick]);
  return (
    <>
      {items.length > 0 ? <FilterTabs label={t('exit.list.quick')} tabs={QUICK.map((key) => ({ key, label: `${t(`exit.list.quicks.${key}`)} (${items.filter(fits[key]).length})` }))} value={quick} onChange={setQuick} /> : null}
      {truncated ? <InlineMessage tone="warning">{t('exit.list.truncated')}</InlineMessage> : null}
      {shown.length > 0 ? <CasesTable items={shown} paid={paid} /> : <EmptyState icon={UserRoundMinusIcon} title={t(items.length === 0 ? 'exit.list.emptyOpen' : 'exit.list.emptyFiltered')} description={items.length === 0 ? t('exit.list.emptyText') : undefined} />}
    </>
  );
}

/** Cancelled ones, or all: page by page, newest first. */
function PagedCases({ view, paid }: { view: Exclude<View, 'open'>; paid: Paid }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const list = usePaged((cursor) => exitApi.list(client, { ...(view === 'cancelled' ? { status: 'CANCELLED' as const } : {}), ...(cursor ? { cursor } : {}) }), [client, view]);
  if (list.state.status === 'loading') return <LoadingState lines={6} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  if (list.items.length === 0) return <EmptyState icon={UserRoundMinusIcon} title={t(view === 'cancelled' ? 'exit.list.emptyCancelled' : 'exit.list.emptyAll')} />;
  return (
    <>
      <CasesTable items={list.items} paid={paid} />
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
    </>
  );
}

const dueOf = (c: ExitCase, paid: Paid) => dueState(c, c.settlement_id ? paid?.get(c.settlement_id) : undefined);

function CasesTable({ items, paid }: { items: readonly ExitCase[]; paid: Paid }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const caption = t('exit.list.caption');
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {(['employee', 'reason', 'lastDay', 'dueBy', 'status', 'settlement'] as const).map((key) => (
              <th key={key} scope="col" className={thClasses}>
                {t(`exit.list.col.${key}`)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {items.map((c) => {
            const due = dueOf(c, paid);
            const code = directory.byId.get(c.employee_id)?.employee_code;
            return (
              <tr key={c.id} className="border-t border-border">
                <th scope="row" className={thClasses}>
                  <Link href={EOS_PATHS.exitCase(c.id)} className="text-primary underline-offset-4 hover:underline">
                    {directory.name(c.employee_id) || t('common.unknownEmployee')}
                  </Link>
                  {code ? (
                    <span className="block text-xs text-muted-foreground">
                      <bdi dir="ltr" className="font-mono">{code}</bdi>
                    </span>
                  ) : null}
                </th>
                <td className={tdClasses}>{t(`exit.reason.${c.legal_reason}`)}</td>
                <td className={cn(tdClasses, 'whitespace-nowrap')}>{dates.civil(c.last_working_day)}</td>
                <td className={tdClasses}>
                  {c.status === 'CANCELLED' ? (
                    <NoneYet />
                  ) : (
                    <span className="flex flex-col items-start gap-1 whitespace-nowrap">
                      {dates.civil(c.due_by)}
                      {due ? (
                        <Badge tone={due === 'late' ? 'danger' : 'warning'} icon={AlertTriangleIcon}>
                          {t(`exit.list.due.${due}`)}
                        </Badge>
                      ) : null}
                    </span>
                  )}
                </td>
                <td className={tdClasses}>
                  <ExitStatusBadge status={c.status} />
                </td>
                <td className={tdClasses}>{c.settlement_status ? <SettlementStatusBadge status={c.settlement_status} /> : <NoneYet />}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}

function NoneYet() {
  const { t } = useEosTranslation();
  return (
    <span className="text-muted-foreground">
      <span aria-hidden="true">—</span>
      <span className="sr-only">{t('exit.list.none')}</span>
    </span>
  );
}
