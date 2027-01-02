import { ArrowDownIcon, ArrowUpIcon, GripVerticalIcon, PencilIcon, PlusIcon, ScaleIcon, Trash2Icon } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Notice } from '@/modules/approvals/approvalsUi';
import { callNoContent } from '../scheduleUi';
import { useDuration } from '../timeUi';
import { TIME_PATHS } from '../paths';
import { useScheduleTranslation } from '../useScheduleTranslation';
import { PolicyConflicts } from './PolicyConflicts';
import { PolicyDialog } from './PolicyDialog';
import { policiesApi } from './policiesApi';
import { POLICY_KINDS, type TimePolicy, type TimePolicyKind, countsWholeLateness, limitsOf, movedIds, multiplierText, placedIds } from './policyModel';
import { DeletePolicyDialog, NoStartDateNotice, PolicyRefusal } from './policyUi';
import { RelatedSettings } from './RelatedSettings';
import { TimeOffDays } from './TimeOffDays';

export const policiesPath = (kind: TimePolicyKind) => (kind === 'OVERTIME' ? TIME_PATHS.policies : `${TIME_PATHS.policies}?kind=${kind}`);

/** `?kind=` of the page (anything else is the overtime tab). */
export function readPolicyKind(search: string): TimePolicyKind {
  const kind = new URLSearchParams(search).get('kind');
  return POLICY_KINDS.find((candidate) => candidate === kind) ?? 'OVERTIME';
}

// PUNCH_LOCATION (T-0242) is listed on the punch places page (W1, `PolicyList` below); it is never a tab here.
const TAB_KEY: Record<TimePolicyKind, string> = { OVERTIME: 'overtime', EXCUSE: 'excuse', PUNCH_CORRECTION: 'correction', PUNCH_LOCATION: 'location' };

/**
 * `/admin/time/policies` — the company's overtime, excuse and punch-correction policies (T-0237), one tab per kind.
 * Each list is in the order the server applies them: the first one that covers an employee wins. Reading needs a
 * company-wide `time.attendance.read`; changing, adding, ordering and deleting need `time.shift.manage`. The server
 * decides both again.
 */
export function PoliciesPage() {
  const { t } = useScheduleTranslation();
  const kind = readPolicyKind(useLocationSearch());
  const tabs = useRef<Array<HTMLButtonElement | null>>([]);
  const { counts, onCount } = usePolicyCounts(kind);

  function onTabKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const step = { ArrowLeft: 1, ArrowRight: -1, Home: -index, End: POLICY_KINDS.length - 1 - index }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    // Right-to-left first: the next tab is on the left in Arabic.
    const rtl = document.documentElement.dir === 'rtl';
    const move = event.key === 'ArrowLeft' || event.key === 'ArrowRight' ? (rtl ? step : -step) : step;
    const next = (index + move + POLICY_KINDS.length) % POLICY_KINDS.length;
    navigate(policiesPath(POLICY_KINDS[next]!));
    tabs.current[next]?.focus();
  }

  return (
    <>
      <PageHeader title={t('policies.title')} subtitle={t('policies.subtitle')} />
      <div role="tablist" aria-label={t('policies.tabs')} className="mb-4 flex flex-wrap gap-2 border-b border-border">
        {POLICY_KINDS.map((tab, index) => (
          <button
            key={tab}
            ref={(element) => {
              tabs.current[index] = element;
            }}
            type="button"
            role="tab"
            id={`policies-tab-${tab}`}
            aria-selected={tab === kind}
            aria-controls="policies-panel"
            tabIndex={tab === kind ? 0 : -1}
            onKeyDown={(event) => onTabKey(event, index)}
            onClick={() => navigate(policiesPath(tab))}
            className="-mb-px min-h-(--control-height) border-b-2 border-transparent px-3 text-sm font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring aria-selected:border-primary aria-selected:text-foreground"
          >
            {t(`policies.kind.${TAB_KEY[tab]}`)}{' '}
            {counts[tab] === undefined ? null : (
              <span className="ms-2 inline-flex min-w-6 justify-center rounded-badge border border-border bg-muted px-1.5 text-xs tabular-nums text-muted-foreground">{counts[tab]}</span>
            )}
          </button>
        ))}
      </div>
      <div role="tabpanel" id="policies-panel" aria-labelledby={`policies-tab-${kind}`}>
        <PolicyList key={kind} kind={kind} onCount={onCount} />
        {kind === 'OVERTIME' || kind === 'EXCUSE' ? <RelatedSettings kind={kind} /> : null}
      </div>
    </>
  );
}

/** How many policies each tab holds: the open one tells its own, the others are read once. Unknown: no number. */
function usePolicyCounts(open: TimePolicyKind) {
  const client = useApiClient();
  const [counts, setCounts] = useState<Partial<Record<TimePolicyKind, number>>>({});
  const onCount = useCallback((kind: TimePolicyKind, count: number) => setCounts((prev) => (prev[kind] === count ? prev : { ...prev, [kind]: count })), []);
  const [first] = useState(open);
  useEffect(() => {
    let current = true;
    for (const kind of POLICY_KINDS) {
      if (kind === first) continue;
      void callApi(() => policiesApi.list(client, kind)).then((outcome) => {
        if (current && outcome.ok) onCount(kind, outcome.data.items.length);
      });
    }
    return () => {
      current = false;
    };
  }, [client, first, onCount]);
  return { counts, onCount };
}

/** One kind's policies in order, with add / edit / order / delete for `time.shift.manage` (also the punch places page). */
export function PolicyList({ kind, onCount }: { kind: TimePolicyKind; onCount?: (kind: TimePolicyKind, count: number) => void }) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const canManage = permissions.can(PERMISSION.timeShiftManage);
  const list = useApiLoad(() => policiesApi.list(client, kind), [client, kind]);
  const [editing, setEditing] = useState<TimePolicy | 'new' | null>(null);
  const [removing, setRemoving] = useState<TimePolicy | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [orderFailure, setOrderFailure] = useState<ApiFailure | null>(null);
  const [ordering, setOrdering] = useState(false);
  const [dragged, setDragged] = useState<string | null>(null);
  const word = TAB_KEY[kind];
  const count = list.state.status === 'ready' ? list.state.data.items.length : null;
  useEffect(() => {
    if (count !== null) onCount?.(kind, count);
  }, [kind, count, onCount]);

  async function saveOrder(ids: string[], moved: TimePolicy) {
    setOrdering(true);
    setOrderFailure(null);
    setNotice(null);
    const outcome = await callApi(() => policiesApi.order(client, kind, ids));
    setOrdering(false);
    if (!outcome.ok) {
      setOrderFailure(outcome.failure);
      list.reload();
      return;
    }
    list.setData(outcome.data);
    setNotice(t('policies.moved', { name: moved.name, position: ids.indexOf(moved.id) + 1 }));
  }

  const add = canManage ? (
    <Button type="button" onClick={() => setEditing('new')} className="w-full sm:w-auto">
      <PlusIcon aria-hidden="true" />
      {t(`policies.add.${word}`)}
    </Button>
  ) : null;

  if (list.state.status === 'loading') return <LoadingState lines={4} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  const items = list.state.data.items;
  const ids = items.map((item) => item.id);
  const conflicts = list.state.data.conflicts;
  const names = new Map(items.map((item) => [item.id, item.name]));

  return (
    <>
      <div className="mb-4 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <InlineMessage tone="info" className="sm:max-w-2xl">
          <p>{t('policies.order')}</p>
          {kind === 'PUNCH_LOCATION' ? <p className="mt-1">{t('policies.location.orderDefault')}</p> : null}
          {canManage ? <p className="mt-1">{t('policies.orderHow')}</p> : null}
        </InlineMessage>
        {add}
      </div>
      {kind === 'OVERTIME' ? <TimeOffDays canChange={canManage} /> : null}
      {kind === 'EXCUSE' ? (
        <InlineMessage tone="info" className="mb-4">
          <p>{t('policies.excuse.applied')}</p>
          <p className="mt-1">{t('policies.excuse.effects')}</p>
        </InlineMessage>
      ) : null}
      <Notice text={notice} />
      {orderFailure ? (
        <div className="mb-4">
          <PolicyRefusal failure={orderFailure} />
        </div>
      ) : null}
      {items.length === 0 ? (
        <EmptyState icon={ScaleIcon} title={t('policies.emptyTitle')} description={t('policies.empty')} action={add} />
      ) : (
        <div className="rounded-card border border-border bg-card">
          {kind === 'OVERTIME' ? <OvertimeHeader actions={canManage} /> : null}
          <ol aria-label={t(`policies.list.${word}`)} aria-busy={ordering} className="flex flex-col divide-y divide-border">
            {items.map((policy, index) => (
              <li
                key={policy.id}
                aria-label={policy.name}
                draggable={canManage && !ordering}
                onDragStart={(event) => {
                  event.dataTransfer.effectAllowed = 'move';
                  event.dataTransfer.setData('text/plain', policy.id);
                  setDragged(policy.id);
                }}
                onDragEnd={() => setDragged(null)}
                onDragOver={(event) => {
                  if (dragged) event.preventDefault();
                }}
                onDrop={(event) => {
                  event.preventDefault();
                  const moved = items.find((item) => item.id === dragged);
                  setDragged(null);
                  if (!moved || moved.id === policy.id) return;
                  void saveOrder(placedIds(ids, moved.id, index), moved);
                }}
                className={cn('flex flex-col gap-2 px-4 py-3 text-sm sm:flex-row sm:items-center sm:gap-4', dragged === policy.id && 'opacity-60')}
              >
                <div className="flex items-center gap-2 sm:w-8">
                  {canManage ? <GripVerticalIcon aria-hidden="true" className="hidden size-4 cursor-grab text-muted-foreground sm:block" /> : null}
                  <span className="font-mono tabular-nums text-muted-foreground">{index + 1}</span>
                </div>
                {policy.overtime ? <OvertimeColumns policy={policy} overtime={policy.overtime} /> : <PolicySummary policy={policy} />}
                {canManage ? (
                  <div className={cn('flex flex-wrap gap-1 sm:ms-auto', kind === 'OVERTIME' && 'sm:w-44 sm:shrink-0')}>
                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      disabled={ordering || index === 0}
                      aria-label={t('policies.up', { name: policy.name })}
                      onClick={() => {
                        const next = movedIds(ids, policy.id, -1);
                        if (next) void saveOrder(next, policy);
                      }}
                    >
                      <ArrowUpIcon aria-hidden="true" />
                    </Button>
                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      disabled={ordering || index === items.length - 1}
                      aria-label={t('policies.down', { name: policy.name })}
                      onClick={() => {
                        const next = movedIds(ids, policy.id, 1);
                        if (next) void saveOrder(next, policy);
                      }}
                    >
                      <ArrowDownIcon aria-hidden="true" />
                    </Button>
                    <Button type="button" size="icon" variant="ghost" aria-label={t('policies.edit', { name: policy.name })} onClick={() => setEditing(policy)}>
                      <PencilIcon aria-hidden="true" />
                    </Button>
                    <Button type="button" size="icon" variant="ghost" aria-label={t('policies.delete', { name: policy.name })} onClick={() => setRemoving(policy)}>
                      <Trash2Icon aria-hidden="true" />
                    </Button>
                  </div>
                ) : null}
              </li>
            ))}
          </ol>
        </div>
      )}
      {conflicts ? (
        <div className="mt-4">
          <PolicyConflicts conflicts={conflicts} names={names} />
        </div>
      ) : null}
      {editing ? (
        <PolicyDialog
          kind={kind}
          names={names}
          policy={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={(saved) => {
            setEditing(null);
            setNotice(t('policies.saved', { name: saved.name }));
            list.reload();
          }}
        />
      ) : null}
      {removing ? (
        <DeletePolicyDialog
          title={t('policies.deleteTitle', { name: removing.name })}
          blocked={items.length === 1 || removing.is_default === true}
          onClose={() => setRemoving(null)}
          onConfirm={async () => {
            const failure = await callNoContent(() => policiesApi.remove(client, removing.id, removing.version));
            if (failure) return failure;
            setRemoving(null);
            setNotice(t('policies.deleted', { name: removing.name }));
            list.reload();
            return null;
          }}
        >
          <p>
            {items.length === 1
              ? t('policies.refused.LAST_POLICY')
              : removing.is_default
                ? t('policies.refused.IS_DEFAULT')
                : removing.employee_count_hidden
                  ? t('policies.deleteConfirmHidden')
                  : t('policies.deleteConfirm', { n: removing.employee_count })}
          </p>
          {items.length === 1 || removing.is_default ? null : <NoStartDateNotice kind={kind} deleting />}
          {items.length > 1 && countsWholeLateness(removing.excuse) ? <InlineMessage tone="warning">{t('policies.excuse.deleteWholeLateness')}</InlineMessage> : null}
        </DeletePolicyDialog>
      ) : null}
    </>
  );
}

const COLUMNS = 'sm:grid-cols-5';

/** The names of the columns above the overtime policies; each cell carries its own for a reader that does not see them. */
function OvertimeHeader({ actions }: { actions: boolean }) {
  const { t } = useScheduleTranslation();
  return (
    <div aria-hidden="true" className="hidden items-center gap-4 border-b border-border bg-muted px-4 py-2 text-xs font-medium text-muted-foreground sm:flex">
      <span className="w-8 shrink-0" />
      <div className={cn('grid min-w-0 flex-1 gap-4', COLUMNS)}>
        {(['name', 'covers', 'count', 'limits', 'rate'] as const).map((column) => (
          <span key={column}>{t(`policies.column.${column}`)}</span>
        ))}
      </div>
      {actions ? <span className="w-44 shrink-0" /> : null}
    </div>
  );
}

function OvertimeColumns({ policy, overtime }: { policy: TimePolicy; overtime: NonNullable<TimePolicy['overtime']> }) {
  const { t } = useScheduleTranslation();
  const duration = useDuration();
  const covers = useCovers();
  const { money, time_off_enabled: timeOff } = overtime;
  const limits = limitsOf(overtime);
  const ways = [
    money.enabled ? t('policies.fact.paid', { rate: multiplierText(money.multiplier_bp ?? 15_000) }) : null,
    timeOff ? t('policies.fact.timeOff') : null,
  ].filter((way) => way !== null);
  const cell = (column: 'covers' | 'count' | 'limits' | 'rate', value: ReactNode) => (
    <div className="flex min-w-0 flex-wrap gap-x-2 sm:block">
      <dt className="text-muted-foreground sm:sr-only">{t(`policies.column.${column}`)}</dt>
      <dd className="min-w-0 break-words">{value}</dd>
    </div>
  );
  const lines = (values: readonly string[]) => values.map((value) => <span key={value} className="block">{value}</span>);
  return (
    <div className={cn('grid min-w-0 flex-1 grid-cols-1 gap-1 sm:items-center sm:gap-4', COLUMNS)}>
      <p className="min-w-0 font-medium break-words text-foreground">{policy.name}</p>
      <dl className="contents">
        {cell('covers', covers(policy))}
        {cell('count', policy.employee_count_hidden ? t('policies.countHidden') : policy.employee_count)}
        {cell('limits', limits.length === 0 ? t('policies.fact.unlimited') : lines(limits.map(({ period, minutes }) => t(`policies.fact.limit.${period}`, { value: duration(minutes) }))))}
        {cell('rate', lines(ways))}
      </dl>
    </div>
  );
}

/** Whom a policy names, in words. */
function useCovers() {
  const { t } = useScheduleTranslation();
  return (policy: TimePolicy): string =>
    policy.applies_to_all
      ? t('policies.covers.all')
      : [
          policy.org_unit_ids.length > 0 ? t('policies.covers.units', { n: policy.org_unit_ids.length }) : null,
          (policy.group_ids?.length ?? 0) > 0 ? t('policies.covers.groups', { n: policy.group_ids?.length }) : null,
          policy.employee_ids.length > 0 ? t('policies.covers.people', { n: policy.employee_ids.length }) : null,
        ]
          .filter(Boolean)
          .join(t('common.list'));
}

/** One line of the list: name, whom it covers, how many it wins for today, and its main rules. */
function PolicySummary({ policy }: { policy: TimePolicy }) {
  const { t } = useScheduleTranslation();
  const covers = useCovers()(policy);
  const dates = useDateFormatters();
  const facts: string[] = [];
  if (policy.excuse) {
    facts.push(t('policies.fact.kinds', { n: policy.excuse.kinds.length }));
    facts.push(t(`policies.reasons.${policy.excuse.reasons}`));
    const { whole_lateness_over_grace: whole, whole_lateness_from: from } = policy.excuse;
    if (whole) facts.push(from ? t('policies.fact.wholeLateness', { date: dates.civil(from) }) : t('policies.fact.wholeLatenessNoDay'));
  }
  if (policy.punch_correction) {
    const { monthly_requests: cap, submit_within_days: window } = policy.punch_correction;
    facts.push(cap === null ? t('policies.fact.noCap') : t('policies.fact.cap', { n: cap }));
    facts.push(window === null ? t('policies.fact.noWindow') : t('policies.fact.window', { n: window }));
  }
  if (policy.punch_location) {
    const { mode, channels } = policy.punch_location;
    facts.push(t(`policies.location.modes.${mode}.title`));
    if (mode !== 'BLOCKED') facts.push(channels.map((channel) => t(`policies.location.channelShort.${channel}`)).join(t('common.list')));
  }
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <p className="font-medium text-foreground">
        {policy.name}
        {policy.is_default ? <span className="ms-2 rounded-badge border border-border px-2 text-xs font-normal text-muted-foreground">{t('policies.location.defaultBadge')}</span> : null}
      </p>
      <p className="text-muted-foreground">
        {covers} · {policy.employee_count_hidden ? t('policies.countHidden') : t('policies.count', { n: policy.employee_count })}
      </p>
      <p className="text-muted-foreground">{facts.join(' · ')}</p>
    </div>
  );
}
