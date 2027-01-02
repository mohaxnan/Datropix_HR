import { AlarmClockIcon, AlertTriangleIcon, BanknoteIcon, Building2Icon, CheckIcon, EyeIcon, FilterIcon, LoaderIcon, type LucideIcon, PlusIcon, SearchIcon, UserRoundMinusIcon, WalletIcon, XIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { Schemas } from '@datropix/api-client';
import { daysBetween, instantToCivilDate } from '@datropix/date-utils';
import { currentLocale } from '@/app/i18n';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, LoadMore, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { usePaged } from '@/modules/approvals/usePaged';
import { SortHeader } from '@/modules/people/list/SortHeader';
import { EXIT_PLANS_PATH } from '@/modules/tasks/exitPlans/planModel';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { Money, SettlementStatusBadge, TwoDates, moneyClasses, tdClasses, thClasses } from '../eosUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { CASE_GROUPS, type CaseFilters, type CaseGroup, type CaseOrder, type CaseSort, DEFAULT_ORDER, NO_FILTERS, paidOf, panelCount, queryOf, settlementOf, sortedBy, withoutPanel } from './caseFilters';
import { CaseFiltersPanel } from './CaseFiltersPanel';
import { exitApi } from './exitApi';
import { useCaseMoney } from './exitLists';
import { type ExitCase, type Stage, isOpen, progressOf, stagesOf, unknownOf } from './exitModel';
import { ExitStatusBadge, ProgressBar } from './exitUi';
import { ResignationRequests } from './ResignationRequests';

type LegalEntity = Schemas['LegalEntity'];
const PAGE = 50;
/** The longest text the server searches for. */
const SEARCH_MAX = 100;

/** `/eos/exits`: everybody who is leaving or has left, when, and how far it has come. */
export function ExitCasesPage() {
  const { t } = useEosTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.eosExitRead)) return <DeniedState />;
  const mayPlans = can(PERMISSION.taskRuleManage);
  return (
    <>
      {can(PERMISSION.eosRead) ? (
        <Link href={EOS_PATHS.list} className="mb-4 inline-block text-sm text-primary underline-offset-4 hover:underline">
          {t('calc.back')}
        </Link>
      ) : null}
      <PageHeader
        title={t('exit.list.title')}
        subtitle={t('exit.list.subtitle')}
        actions={
          <>
            {can(PERMISSION.eosExitManage) ? (
              <Button asChild className="max-md:h-11">
                <Link href={EOS_PATHS.newExitCase()}>
                  <UserRoundMinusIcon aria-hidden="true" />
                  {t('exit.list.new')}
                </Link>
              </Button>
            ) : null}
            {mayPlans ? (
              <Button asChild variant="outline" className="max-md:h-11">
                <Link href={EXIT_PLANS_PATH}>
                  <PlusIcon aria-hidden="true" />
                  {t('exit.list.addPlan')}
                </Link>
              </Button>
            ) : null}
          </>
        }
      />
      {mayPlans ? (
        <nav aria-label={t('exit.list.parts')} className="mb-6 flex gap-6 border-b border-border text-sm">
          <Link href={EOS_PATHS.exits} aria-current="page" className="-mb-px inline-flex min-h-11 items-center border-b-2 border-primary font-semibold">
            {t('exit.list.follow')}
          </Link>
          <Link href={EXIT_PLANS_PATH} className="inline-flex min-h-11 items-center text-muted-foreground hover:text-foreground">
            {t('exit.list.plans')}
          </Link>
        </nav>
      ) : null}
      <Cases />
      <ResignationRequests />
    </>
  );
}

type Tagged = Schemas['ExitCasePage'] & { /** The filters these counts are under. */ asked: string };

function Cases() {
  const { t, i18n } = useEosTranslation();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  const client = useApiClient();
  const today = useTodayCivilDate();
  const maySettlements = usePermissions().can(PERMISSION.eosRead);
  const directory = useEmployeeDirectory();
  // Which company he belongs to is said only where there is more than one. Without the names there is no such column.
  const companies = useApiLoad(() => approvalsApi.listLegalEntities(client), [client]);
  const entities = companies.state.status === 'ready' ? companies.state.data.items : [];
  const [filters, setFilters] = useState<CaseFilters>(NO_FILTERS);
  const [typed, setTyped] = useState('');
  const [order, setOrder] = useState<CaseOrder>(DEFAULT_ORDER);
  const [panel, setPanel] = useState(false);
  const { rest, group } = queryOf(filters, order, language);
  const asked = JSON.stringify(rest);
  const list = usePaged<ExitCase, Tagged>(
    async (cursor) => {
      const answer = await exitApi.list(client, { limit: PAGE, ...rest, group, cursor });
      return answer.data ? { ...answer, data: { ...answer.data, asked } } : answer;
    },
    [client, asked, group],
  );
  const answer = list.state.status === 'ready' ? list.state.data : null;
  const [counted, setCounted] = useState<Tagged | null>(null);
  if (answer && answer !== counted) setCounted(answer);
  // Moved to another day between two pages, a case may come twice.
  const items = [...new Map(list.items.map((c) => [c.id, c])).values()];
  const money = useCaseMoney(items, maySettlements);
  const narrowed = panelCount(filters);
  const filtered = narrowed > 0 || filters.groups.length > 0 || filters.q.trim() !== '';

  // Typing a name sends one request.
  useEffect(() => {
    if (typed === filters.q) return;
    const timer = window.setTimeout(() => setFilters((now) => ({ ...now, q: typed })), 300);
    return () => window.clearTimeout(timer);
  }, [typed, filters.q]);

  // No number is shown that changes a moment later: the progress needs all of them.
  const waiting = list.state.status === 'loading' || directory.people.state.status === 'loading' || companies.state.status === 'loading' || (money.loading && money.all === null);
  return (
    <>
      <Cards counts={counted?.asked === asked ? counted.counts : null} groups={filters.groups} onChange={(groups) => setFilters((now) => ({ ...now, groups }))} />
      {money.failed ? (
        <InlineMessage tone="warning" className="mb-4 flex flex-wrap items-center gap-3">
          <p>{t('exit.list.moneyFailed')}</p>
          <Button type="button" variant="outline" size="sm" onClick={money.reload}>
            {t('exit.list.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      <div className="mb-4 flex flex-wrap items-end gap-2">
        <div className="min-w-0 flex-1 basis-60 sm:max-w-sm">
          <Field label={t('exit.list.search')}>{(control) => <Input {...control} type="search" name="q" maxLength={SEARCH_MAX} value={typed} onChange={(event) => setTyped(event.target.value)} />}</Field>
        </div>
        <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setPanel(true)}>
          <FilterIcon aria-hidden="true" />
          {narrowed > 0 ? t('exit.filter.active', { number: narrowed }) : t('exit.filter.title')}
        </Button>
        {narrowed > 0 ? (
          <Button type="button" variant="ghost" className="max-md:h-11" onClick={() => setFilters(withoutPanel)}>
            <XIcon aria-hidden="true" />
            {t('exit.filter.clear')}
          </Button>
        ) : null}
      </div>
      <p role="status" className="mb-2 text-sm text-muted-foreground empty:hidden">
        {answer && answer.total > 0 ? t('exit.list.total', { count: answer.total }) : null}
      </p>
      {list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : waiting ? (
        <LoadingState lines={8} />
      ) : items.length > 0 ? (
        <>
          <CasesTable items={items} money={money} directory={directory} entities={entities} today={today} order={order} onSort={(sort) => setOrder((now) => sortedBy(now, sort))} amounts={maySettlements && money.all !== null} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      ) : filtered ? (
        <EmptyState
          icon={SearchIcon}
          title={t('exit.list.emptyFiltered')}
          action={
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                setTyped('');
                setFilters(NO_FILTERS);
              }}
            >
              {t('exit.filter.clear')}
            </Button>
          }
        />
      ) : (
        <EmptyState icon={UserRoundMinusIcon} title={t('exit.list.empty')} description={t('exit.list.emptyText')} />
      )}
      {panel ? (
        <CaseFiltersPanel
          filters={filters}
          onClose={() => setPanel(false)}
          onApply={(next) => {
            // The search may have moved on while the panel was open.
            setFilters((now) => ({ ...next, q: now.q }));
            setPanel(false);
          }}
        />
      ) : null}
    </>
  );
}

const CARDS: Record<CaseGroup, { count: keyof Schemas['ExitCaseCounts']; icon: LucideIcon; tone: string }> = {
  LAST_DAY_THIS_WEEK: { count: 'last_day_this_week', icon: AlarmClockIcon, tone: 'bg-danger-bg text-danger-fg' },
  WAITING_TO_START: { count: 'waiting_to_start', icon: AlertTriangleIcon, tone: 'bg-warning-bg text-warning-fg' },
  UNDER_WAY: { count: 'under_way', icon: LoaderIcon, tone: 'bg-success-bg text-success-fg' },
  COMPLETED: { count: 'completed', icon: CheckIcon, tone: 'bg-muted text-muted-foreground' },
  CANCELLED: { count: 'cancelled', icon: XIcon, tone: 'bg-muted text-muted-foreground' },
};

/** The counts under the search and the filters; each one ticked narrows the list. `counts` null: not known yet. */
function Cards({ counts, groups, onChange }: { counts: Schemas['ExitCaseCounts'] | null; groups: readonly CaseGroup[]; onChange: (next: CaseGroup[]) => void }) {
  const { t } = useEosTranslation();
  return (
    <div role="group" aria-label={t('exit.list.cardsLabel')} className="mb-6 grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
      {CASE_GROUPS.map((key) => {
        const { count, icon: Icon, tone } = CARDS[key];
        const on = groups.includes(key);
        return (
          <label key={key} className={cn('flex cursor-pointer flex-col gap-2 rounded-card border bg-card p-3 has-focus-visible:ring-2 has-focus-visible:ring-ring', on ? 'border-primary bg-accent' : 'border-border')}>
            <span className="flex items-start gap-2">
              <span aria-hidden="true" className={cn('inline-flex size-8 shrink-0 items-center justify-center rounded-badge', tone)}>
                <Icon className="size-4" />
              </span>
              <span className="min-w-0 flex-1 self-center text-sm text-muted-foreground">{t(`exit.list.cards.${key}`)}</span>
              <input type="checkbox" className="mt-1 size-4 shrink-0 accent-primary" checked={on} onChange={() => onChange(CASE_GROUPS.filter((one) => (one === key ? !on : groups.includes(one))))} />
            </span>{' '}
            <span className="text-2xl font-semibold tabular-nums">{counts ? counts[count] : <span aria-hidden="true">–</span>}</span>
          </label>
        );
      })}
    </div>
  );
}

/** The columns the server can sort by. */
const SORTS = { employee: 'NAME', lastDay: 'LAST_WORKING_DAY', progress: 'PROGRESS' } as const satisfies Record<string, CaseSort>;

/** `directory`: the one the page waited for. Its own would still be loading at first, and the progress wrong. */
function CasesTable({ items, money, directory, entities, today, order, onSort, amounts }: { items: readonly ExitCase[]; money: ReturnType<typeof useCaseMoney>; directory: ReturnType<typeof useEmployeeDirectory>; entities: readonly LegalEntity[]; today: string; order: CaseOrder; onSort: (sort: CaseSort) => void; amounts: boolean }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const caption = t('exit.list.caption');
  const columns = ['employee', ...(entities.length > 1 ? (['entity'] as const) : []), 'status', 'reason', 'lastDay', 'dueBy', 'progress', 'settlement', ...(amounts ? (['amount'] as const) : []), 'updated', 'details'] as const;
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {columns.map((key) =>
              key in SORTS ? (
                <SortHeader key={key} label={t(`exit.list.col.${key}`)} code={SORTS[key as keyof typeof SORTS]} order={order} onSort={onSort} className="align-bottom" />
              ) : (
              <th key={key} scope="col" className={cn('align-bottom', key === 'amount' ? cn(moneyClasses, 'align-bottom font-medium whitespace-normal') : thClasses)}>
                {key === 'details' ? <span className="sr-only">{t('exit.list.col.details')}</span> : t(`exit.list.col.${key}`)}
              </th>
              ),
            )}
          </tr>
        </thead>
        <tbody>
          {items.map((c) => {
            const employee = directory.byId.get(c.employee_id);
            const name = directory.name(c.employee_id) || t('common.unknownEmployee');
            const settlement = settlementOf(c, money.all);
            // More cases are shown than settlements are read: what is not known yet is not called unknown.
            const reading = money.loading && !!c.settlement_id && !settlement;
            const paid = paidOf(c, money.all);
            const stages = stagesOf(c, paid, employee ? employee.status === 'ACTIVE' : undefined);
            const entity = entities.find(({ id }) => id === employee?.legal_entity_id);
            return (
              <tr key={c.id} className="border-t border-border">
                <th scope="row" className={cn(thClasses, 'align-top whitespace-nowrap')}>
                  <Link href={EOS_PATHS.exitCase(c.id)} className="text-primary underline-offset-4 hover:underline">
                    {name}
                  </Link>
                  {employee ? (
                    <span className="block text-xs text-muted-foreground">
                      <bdi dir="ltr" className="font-mono">{employee.employee_code}</bdi>
                    </span>
                  ) : null}
                  {([['businessUnit', c.business_unit, Building2Icon], ['payGroup', c.pay_group, WalletIcon]] as const).map(([key, place, Icon]) =>
                    place ? (
                      <span key={key} title={t(`exit.filter.${key}`)} className="flex max-w-36 items-start gap-1 text-xs font-normal whitespace-normal text-muted-foreground">
                        <Icon aria-hidden="true" className="mt-0.5 size-3 shrink-0" />
                        <span>
                          <span className="sr-only">{t(`exit.filter.${key}`)}: </span>
                          {pick(place.name_ar, place.name_en ?? '')}
                        </span>
                      </span>
                    ) : null,
                  )}
                </th>
                {entities.length > 1 ? <td className={cn(tdClasses, 'min-w-24')}>{entity ? pick(entity.name_ar, entity.name_en) : <NoneYet />}</td> : null}
                <td className={tdClasses}>
                  <ExitStatusBadge status={c.status} />
                </td>
                <td className={cn(tdClasses, 'min-w-24')}>{t(`exit.reason.${c.legal_reason}`)}</td>
                <td className={cn(tdClasses, 'whitespace-nowrap')}>
                  <TwoDates day={c.last_working_day} />
                  <Nearness exitCase={c} today={today} />
                </td>
                <td className={cn(tdClasses, 'whitespace-nowrap')}>
                  {c.status === 'CANCELLED' ? <NoneYet /> : <TwoDates day={c.due_by} />}
                  {c.overdue ? (
                    <span className="mt-1 block">
                      <Badge tone="danger" icon={AlertTriangleIcon}>
                        {t('exit.list.due.late')}
                      </Badge>
                    </span>
                  ) : null}
                </td>
                <td className={tdClasses}>
                  {c.status === 'CANCELLED' ? <NoneYet /> : reading ? <Reading /> : <Progress exitCase={c} stages={stages} />}
                </td>
                <td className={tdClasses}>{settlement?.payment ? <Badge tone="success" icon={BanknoteIcon}>{t('list.payment.PAID')}</Badge> : c.settlement_status ? <SettlementStatusBadge status={c.settlement_status} /> : <NoneYet />}
                  {c.status === 'IN_PROGRESS' && c.employee_owes ? (
                    <span className="mt-1 block">
                      <Badge tone="warning" icon={AlertTriangleIcon}>
                        {t('exit.list.owes')}
                      </Badge>
                    </span>
                  ) : null}
                </td>
                {amounts ? <td className={moneyClasses}>{settlement ? <Money halalas={settlement.net_amount} /> : reading ? <Reading /> : c.settlement_id ? <span className="text-muted-foreground">{t('exit.list.amountUnknown')}</span> : <NoneYet />}</td> : null}
                <td className={tdClasses}>
                  <TwoDates day={instantToCivilDate(c.updated_at)} />
                </td>
                <td className={cn(tdClasses, 'whitespace-nowrap')}>
                  <Link href={EOS_PATHS.exitCase(c.id)} aria-label={t('exit.list.detailsOf', { name })} title={t('exit.list.col.details')} className="inline-flex size-6 items-center max-md:size-11 justify-center text-primary">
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

/**
 * The bar, and under it what it counts. Every task may be done and the dues not closed or the file still open, so what is left
 * of these two is named.
 */
function Progress({ exitCase: c, stages }: { exitCase: ExitCase; stages: readonly Stage[] }) {
  const { t } = useEosTranslation();
  const { percent, tasks } = progressOf(c, stages);
  const names = (some: readonly Stage[]) => some.map(({ key }) => t(`exit.path.${key}`)).join(' · ');
  const last = tasks ? stages.filter(({ key }) => key === 'payment' || key === 'fileClosed') : [];
  const left = last.filter(({ done }) => done === false);
  const unknown = unknownOf(tasks ? last : stages);
  const lines = [
    tasks ? t('exit.list.tasks', { done: tasks.done, total: tasks.total }) : t('exit.path.done', { done: stages.filter(({ done }) => done).length, all: stages.length }),
    ...(left.length > 0 ? [t('exit.list.left', { stages: names(left) })] : []),
    ...(unknown.length > 0 ? [t('exit.list.notKnown', { stages: names(unknown) })] : []),
  ];
  return (
    <>
      <ProgressBar percent={percent} label={`${percent}%`} />
      {lines.map((line) => (
        <span key={line} className="mt-1 block text-xs text-muted-foreground">
          {line}
        </span>
      ))}
    </>
  );
}

/** Beside the last day of an open case, when it is near or over. */
function Nearness({ exitCase: c, today }: { exitCase: ExitCase; today: string }) {
  const { t } = useEosTranslation();
  const left = daysBetween(today, c.last_working_day);
  if (!isOpen(c.status) || left > 7) return null;
  return (
    <span className={cn('mt-1 block text-xs', left < 0 ? 'text-muted-foreground' : 'font-medium text-warning-fg')}>
      {left === 0 ? t('exit.list.near.today') : t(left < 0 ? 'exit.list.near.past' : 'exit.list.near.left', { days: t('exit.days', { count: Math.abs(left) }) })}
    </span>
  );
}

function Reading() {
  const { t } = useEosTranslation();
  return (
    <span className="text-muted-foreground">
      <span aria-hidden="true">…</span>
      <span className="sr-only">{t('exit.list.reading')}</span>
    </span>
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
