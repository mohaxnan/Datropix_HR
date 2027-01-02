import { AlarmClockIcon, AlertTriangleIcon, CheckIcon, EyeIcon, FilterIcon, LoaderIcon, type LucideIcon, PlusIcon, SearchIcon, UserRoundMinusIcon, XIcon } from 'lucide-react';
import { useState } from 'react';
import type { Schemas } from '@datropix/api-client';
import { daysBetween } from '@datropix/date-utils';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, LoadMore, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { EXIT_PLANS_PATH } from '@/modules/tasks/exitPlans/planModel';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { Money, SettlementStatusBadge, moneyClasses, tdClasses, thClasses } from '../eosUi';
import { EOS_PATHS } from '../paths';
import { PaymentBadge } from '../payment/PaymentSection';
import { useEosTranslation } from '../useEosTranslation';
import { type CaseFilters, NO_FILTERS, type Settlements, fits, paidOf, panelCount, settlementOf, withoutPanel } from './caseFilters';
import { CaseFiltersPanel } from './CaseFiltersPanel';
import { loadCases, loadSettlements } from './exitLists';
import { type ExitCase, type ExitCaseStatus, dueState, isOpen, leavesThisWeek, percentOf, stagesOf, unknownOf } from './exitModel';
import { ExitStatusBadge, ProgressBar } from './exitUi';
import { ResignationRequests } from './ResignationRequests';

type LegalEntity = Schemas['LegalEntity'];
const NONE: ClientResult<null> = { data: null, response: new Response() };
/** So many rows are drawn at once. */
const STEP = 50;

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

function Cases() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const maySettlements = usePermissions().can(PERMISSION.eosRead);
  const directory = useEmployeeDirectory();
  const load = useApiLoad(() => loadCases(client), [client]);
  // Amounts and payments stand in the settlements alone.
  const money = useApiLoad(() => (maySettlements ? loadSettlements(client) : Promise.resolve(NONE)), [client, maySettlements]);
  // Which company he belongs to is said only where there is more than one. Without the names there is no such column.
  const companies = useApiLoad(() => approvalsApi.listLegalEntities(client), [client]);
  const entities = companies.state.status === 'ready' ? companies.state.data.items : [];
  const [filters, setFilters] = useState<CaseFilters>(NO_FILTERS);
  const [panel, setPanel] = useState(false);
  const [count, setCount] = useState(STEP);
  const people = directory.people.state.status;
  // No number is shown that changes a moment later: the progress needs all three.
  if (load.state.status === 'loading' || money.state.status === 'loading' || people === 'loading' || companies.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  const { items, truncated } = load.state.data;
  const settlements = money.state.status === 'ready' ? money.state.data : null;
  const names = (c: ExitCase) => {
    const one = directory.byId.get(c.employee_id);
    return one ? [one.full_name_ar, one.full_name_en, one.employee_code].join('\n') : '';
  };
  const shown = items.filter((c) => fits(c, filters, today, settlements, names(c)));
  const narrowed = panelCount(filters);
  const change = (next: CaseFilters) => {
    setFilters(next);
    setCount(STEP);
  };
  return (
    <>
      <Cards items={items} today={today} filters={filters} onChange={change} />
      {truncated ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('exit.list.truncated')}
        </InlineMessage>
      ) : null}
      {money.state.status === 'failed' ? (
        <InlineMessage tone="warning" className="mb-4 flex flex-wrap items-center gap-3">
          <p>{t('exit.list.moneyFailed')}</p>
          <Button type="button" variant="outline" size="sm" onClick={money.reload}>
            {t('exit.list.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      <div className="mb-4 flex flex-wrap items-end gap-2">
        {people === 'ready' ? (
          <div className="min-w-0 flex-1 basis-60 sm:max-w-sm">
            <Field label={t('exit.list.search')}>{(control) => <Input {...control} type="search" name="q" value={filters.q} onChange={(event) => change({ ...filters, q: event.target.value })} />}</Field>
          </div>
        ) : null}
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
      </div>
      <p role="status" className="mb-2 text-sm text-muted-foreground">
        {items.length > 0 ? t('exit.list.shown', { shown: shown.length, all: items.length }) : ''}
      </p>
      {shown.length > 0 ? (
        <>
          <CasesTable items={shown.slice(0, count)} settlements={settlements} directory={directory} entities={entities} today={today} amounts={settlements !== null} />
          <LoadMore hasMore={shown.length > count} loading={false} failure={null} onClick={() => setCount((now) => now + STEP)} />
        </>
      ) : items.length === 0 ? (
        <EmptyState icon={UserRoundMinusIcon} title={t('exit.list.empty')} description={t('exit.list.emptyText')} />
      ) : (
        <EmptyState
          icon={SearchIcon}
          title={t('exit.list.emptyFiltered')}
          action={
            <Button type="button" variant="outline" onClick={() => change(NO_FILTERS)}>
              {t('exit.filter.clear')}
            </Button>
          }
        />
      )}
      {panel ? (
        <CaseFiltersPanel
          filters={filters}
          payments={settlements !== null}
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

const CARDS: ReadonlyArray<{ key: 'week' | ExitCaseStatus; icon: LucideIcon; tone: string }> = [
  { key: 'week', icon: AlarmClockIcon, tone: 'bg-danger-bg text-danger-fg' },
  { key: 'DRAFT', icon: AlertTriangleIcon, tone: 'bg-warning-bg text-warning-fg' },
  { key: 'IN_PROGRESS', icon: LoaderIcon, tone: 'bg-success-bg text-success-fg' },
  { key: 'COMPLETED', icon: CheckIcon, tone: 'bg-muted text-muted-foreground' },
  { key: 'CANCELLED', icon: XIcon, tone: 'bg-muted text-muted-foreground' },
];

/** The counts of the whole list; each one ticked narrows it. */
function Cards({ items, today, filters, onChange }: { items: readonly ExitCase[]; today: string; filters: CaseFilters; onChange: (next: CaseFilters) => void }) {
  const { t } = useEosTranslation();
  return (
    <div role="group" aria-label={t('exit.list.cardsLabel')} className="mb-6 grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
      {CARDS.map(({ key, icon: Icon, tone }) => {
        const on = key === 'week' ? filters.week : filters.statuses.includes(key);
        const number = items.filter((c) => (key === 'week' ? leavesThisWeek(c, today) : c.status === key)).length;
        const toggle = () => onChange(key === 'week' ? { ...filters, week: !on } : { ...filters, statuses: on ? filters.statuses.filter((one) => one !== key) : [...filters.statuses, key] });
        return (
          <label key={key} className={cn('flex cursor-pointer flex-col gap-2 rounded-card border bg-card p-3 has-focus-visible:ring-2 has-focus-visible:ring-ring', on ? 'border-primary bg-accent' : 'border-border')}>
            <span className="flex items-start gap-2">
              <span aria-hidden="true" className={cn('inline-flex size-8 shrink-0 items-center justify-center rounded-badge', tone)}>
                <Icon className="size-4" />
              </span>
              <span className="min-w-0 flex-1 self-center text-sm text-muted-foreground">{t(`exit.list.cards.${key}`)}</span>
              <input type="checkbox" className="mt-1 size-4 shrink-0 accent-primary" checked={on} onChange={toggle} />
            </span>{' '}
            <span className="text-2xl font-semibold tabular-nums">{number}</span>
          </label>
        );
      })}
    </div>
  );
}

/** `directory`: the one the page waited for. Its own would still be loading at first, and the progress wrong. */
function CasesTable({ items, settlements, directory, entities, today, amounts }: { items: readonly ExitCase[]; settlements: Settlements; directory: ReturnType<typeof useEmployeeDirectory>; entities: readonly LegalEntity[]; today: string; amounts: boolean }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const caption = t('exit.list.caption');
  const columns = ['employee', ...(entities.length > 1 ? (['entity'] as const) : []), 'status', 'reason', 'lastDay', 'dueBy', 'progress', 'settlement', ...(amounts ? (['amount'] as const) : []), 'details'] as const;
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {columns.map((key) => (
              <th key={key} scope="col" className={cn('align-bottom', key === 'amount' ? cn(moneyClasses, 'align-bottom font-medium whitespace-normal') : thClasses)}>
                {key === 'details' ? <span className="sr-only">{t('exit.list.col.details')}</span> : t(`exit.list.col.${key}`)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {items.map((c) => {
            const employee = directory.byId.get(c.employee_id);
            const name = directory.name(c.employee_id) || t('common.unknownEmployee');
            const settlement = settlementOf(c, settlements);
            const paid = paidOf(c, settlements);
            const due = dueState(c, paid);
            const stages = stagesOf(c, paid, employee ? employee.status === 'ACTIVE' : undefined);
            const percent = percentOf(stages);
            const unknown = unknownOf(stages);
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
                  {due ? (
                    <span className="mt-1 block">
                      <Badge tone={due === 'late' ? 'danger' : 'warning'} icon={AlertTriangleIcon}>
                        {t(`exit.list.due.${due}`)}
                      </Badge>
                    </span>
                  ) : null}
                </td>
                <td className={tdClasses}>
                  {c.status === 'CANCELLED' ? <NoneYet /> : (
                    <>
                      <ProgressBar percent={percent} label={`${percent}%`} />
                      {unknown.length > 0 ? <span className="mt-1 block text-xs text-muted-foreground">{t('exit.list.notKnown', { stages: unknown.map(({ key }) => t(`exit.path.${key}`)).join(' · ') })}</span> : null}
                    </>
                  )}
                </td>
                <td className={tdClasses}>{settlement?.payment ? <PaymentBadge settlement={settlement} /> : c.settlement_status ? <SettlementStatusBadge status={c.settlement_status} /> : <NoneYet />}</td>
                {amounts ? <td className={moneyClasses}>{settlement ? <Money halalas={settlement.net_amount} /> : <NoneYet />}</td> : null}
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

/** Both calendars, one under the other: a table of this many columns has no room for them in one line. */
function TwoDates({ day }: { day: string }) {
  const text = useDateFormatters().civil(day);
  return text.split(' · ').map((part) => (
    <span key={part} className="block">
      {part}{' '}
    </span>
  ));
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
