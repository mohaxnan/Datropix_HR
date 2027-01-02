import { ArchiveIcon, ArrowRightIcon, CircleCheckIcon, ClipboardListIcon, PencilLineIcon, PlusIcon, StarIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { ExitCasesLink } from '@/modules/eos/exit/ExitCasesLink';
import { ConfirmDialog } from '../TaskDialogs';
import { RulePath } from '../admin/RulePath';
import { RULES_PATH } from '../admin/ruleModel';
import { useTasksTranslation } from '../useTasksTranslation';
import { PlanDialog } from './PlanDialog';
import { PlanMatch } from './PlanMatch';
import { type ExitPlan, type ExitPlanStatus, NO_REQUEST, coverage, exitPlansApi, isStale, planActions, refusalOf } from './planModel';
import { type PlanLookups, useAudienceText, usePlanLookups } from './usePlanLookups';

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** `/tasks/exit-plans` (T-0258 S1): the company's exit plans, who each applies to, and which one a leaver gets. */
export function ExitPlansPage() {
  const { t } = useTasksTranslation();
  const { can } = usePermissions();
  return (
    <>
      <Link href={RULES_PATH} className="mb-2 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('plan.back')}
      </Link>
      {can(PERMISSION.taskRuleManage) ? (
        <Plans />
      ) : (
        <>
          <PageHeader title={t('plan.title')} />
          <DeniedState title={t('plan.denied')} headingLevel={2} />
        </>
      )}
    </>
  );
}

/** An action that changes which cases a plan reaches: asked first, with its effect in words. */
type Asked = { plan: ExitPlan; action: 'publish' | 'unpublish' | 'archive' | 'makeDefault' | 'dropDefault' };

const STATUS_OF: Record<'publish' | 'unpublish' | 'archive' | 'restore', ExitPlanStatus> = {
  publish: 'PUBLISHED',
  unpublish: 'DRAFT',
  archive: 'ARCHIVED',
  restore: 'DRAFT',
};

function Plans() {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const pick = usePick();
  const lookups = usePlanLookups();
  const load = useApiLoad(() => exitPlansApi.list(client), [client]);
  const search = new URLSearchParams(useLocationSearch()).get('employee');
  const [dialog, setDialog] = useState<{ plan: ExitPlan | null } | null>(null);
  const [asked, setAsked] = useState<Asked | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  // The preview is about the plans as they are: a change of any plan drops its last answer.
  const [changes, setChanges] = useState(0);
  const { state } = load;
  const plans = state.status === 'ready' ? state.data.items : [];
  const nameOf = (plan: ExitPlan) => pick(plan.name_ar, plan.name_en);

  function clear() {
    setNotice(null);
    setFailure(null);
  }

  /** The server orders the list and moves the default mark of another plan: it is read again after a change. */
  async function changed(text: string) {
    setNotice(text);
    setChanges((n) => n + 1);
    const fresh = await callApi(() => exitPlansApi.list(client));
    if (fresh.ok) load.setData(fresh.data);
    else load.reload();
  }

  function openDialog(plan: ExitPlan | null) {
    clear();
    setDialog({ plan });
  }

  function reloadAll() {
    clear();
    load.reload();
  }

  async function run(plan: ExitPlan, action: Asked['action'] | 'restore' | 'duplicate') {
    clear();
    setBusyId(plan.id);
    const outcome = await callApi(() => {
      if (action === 'duplicate') return exitPlansApi.duplicate(client, plan.id);
      if (action === 'makeDefault' || action === 'dropDefault') return exitPlansApi.setDefault(client, plan.id, action === 'makeDefault', plan.version);
      return exitPlansApi.setStatus(client, plan.id, STATUS_OF[action], plan.version);
    });
    setBusyId(null);
    setAsked(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    void changed(t(`plan.done.${action}`, { name: action === 'duplicate' ? nameOf(outcome.data) : nameOf(plan) }));
  }

  const add = (
    <Button type="button" onClick={() => openDialog(null)}>
      <PlusIcon aria-hidden="true" />
      {t('plan.add')}
    </Button>
  );
  const ready = state.status === 'ready';
  const covered = ready ? coverage(plans) : 'covered';
  const currentDefault = plans.find((plan) => plan.is_default);
  return (
    <>
      <PageHeader title={t('plan.title')} subtitle={t('plan.subtitle')} actions={
          <>
            <ExitCasesLink />
            {ready && plans.length > 0 ? add : null}
          </>
        }
      />
      <Notice text={notice} />
      {failure ? <PlanFailure failure={failure} onReload={reloadAll} /> : null}
      {state.status === 'loading' ? <LoadingState lines={6} label={t('plan.loading')} /> : null}
      {state.status === 'failed' ? (
        state.failure.kind === 'denied' ? (
          <DeniedState title={t('plan.denied')} headingLevel={2} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={load.reload} headingLevel={2} />
        )
      ) : null}
      {ready ? (
        <div className="flex flex-col gap-6">
          <HowItWorks />
          {plans.length === 0 ? (
            <EmptyState icon={ClipboardListIcon} title={t('plan.empty')} description={t('plan.empty_text')} action={add} headingLevel={2} />
          ) : (
            <>
              {covered === 'covered' ? null : <InlineMessage tone="warning">{t(`plan.coverage.${covered}`)}</InlineMessage>}
              <ul className="flex flex-col gap-3">
                {plans.map((plan) => (
                  <li key={plan.id}>
                    <PlanCard
                      plan={plan}
                      lookups={lookups}
                      busy={busyId === plan.id}
                      onEdit={() => openDialog(plan)}
                      onAsk={(action) => {
                        clear();
                        setAsked({ plan, action });
                      }}
                      onRun={(action) => void run(plan, action)}
                    />
                  </li>
                ))}
              </ul>
              <PlanMatch key={changes} lookups={lookups} preset={search && UUID.test(search) ? search : null} />
            </>
          )}
        </div>
      ) : null}
      {dialog ? (
        <PlanDialog
          plan={dialog.plan}
          lookups={lookups}
          onClose={() => setDialog(null)}
          onReload={() => {
            setDialog(null);
            load.reload();
          }}
          onSaved={(saved) => {
            const before = dialog.plan;
            setDialog(null);
            void changed(t(!before ? 'plan.saved.new' : saved.status === 'PUBLISHED' ? 'plan.saved.published' : 'plan.saved.draft', { name: nameOf(saved) }));
          }}
        />
      ) : null}
      {asked ? (
        <ConfirmDialog
          title={t(`plan.ask.${asked.action}.title`, { name: nameOf(asked.plan) })}
          text={[
            t(`plan.ask.${asked.action}.text`),
            asked.plan.is_default && (asked.action === 'unpublish' || asked.action === 'archive') ? t('plan.ask.loses_default') : '',
            asked.action === 'makeDefault' && currentDefault ? t('plan.ask.replaces_default', { name: nameOf(currentDefault) }) : '',
          ]
            .filter(Boolean)
            .join(' ')}
          confirmLabel={t(`plan.ask.${asked.action}.confirm`)}
          busy={busyId === asked.plan.id}
          onConfirm={() => void run(asked.plan, asked.action)}
          onClose={() => setAsked(null)}
        />
      ) : null}
    </>
  );
}

/** Why an action was refused: someone was faster, the state does not allow it, or the plan's tasks no longer hold. */
function PlanFailure({ failure, onReload }: { failure: ApiFailure; onReload: () => void }) {
  const { t } = useTasksTranslation();
  const refusal = refusalOf(failure);
  if (!isStale(failure) && !refusal && failure.code !== 'VALIDATION_FAILED') return <SaveFailureMessage failure={failure} />;
  return (
    <InlineMessage tone="warning" role="alert" className="mb-4">
      <span className="flex flex-wrap items-center justify-between gap-2">
        {isStale(failure) ? t('plan.stale') : refusal ? t(`plan.refused.${refusal}`) : t('plan.refused.content')}
        {failure.code === 'VALIDATION_FAILED' ? null : (
          <Button type="button" size="sm" variant="outline" onClick={onReload}>
            {t('rule.reload')}
          </Button>
        )}
      </span>
    </InlineMessage>
  );
}

/** Which plan a leaver gets and when a change counts: said once, above the list. */
function HowItWorks() {
  const { t } = useTasksTranslation();
  const id = useId();
  return (
    <section aria-labelledby={id} className="rounded-card border border-border bg-muted p-4">
      <h2 id={id} className="mb-2 text-sm font-semibold">
        {t('plan.how.title')}
      </h2>
      <ul className="flex list-disc flex-col gap-1 ps-5 text-sm">
        {(['which', 'tie', 'when', 'open_cases', 'none'] as const).map((key) => (
          <li key={key}>{t(`plan.how.${key}`)}</li>
        ))}
      </ul>
    </section>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1 sm:flex-row sm:gap-3">
      <dt className="shrink-0 text-sm font-medium text-muted-foreground sm:w-28">{label}</dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  );
}

const STATUS_LOOK = {
  PUBLISHED: { tone: 'success', icon: CircleCheckIcon },
  DRAFT: { tone: 'muted', icon: PencilLineIcon },
  ARCHIVED: { tone: 'muted', icon: ArchiveIcon },
} as const;

function PlanCard({
  plan,
  lookups,
  busy,
  onEdit,
  onAsk,
  onRun,
}: {
  plan: ExitPlan;
  lookups: PlanLookups;
  busy: boolean;
  onEdit: () => void;
  onAsk: (action: Asked['action']) => void;
  onRun: (action: 'restore' | 'duplicate') => void;
}) {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const audience = useAudienceText(lookups);
  const headingId = useId();
  const name = pick(plan.name_ar, plan.name_en);
  const may = planActions(plan);
  const look = STATUS_LOOK[plan.status];
  const button = (key: string, onClick: () => void) => (
    <Button type="button" size="sm" variant="outline" disabled={busy} aria-label={t(`plan.action.${key}_named`, { name })} onClick={onClick}>
      {t(`plan.action.${key}`)}
    </Button>
  );
  return (
    <article aria-labelledby={headingId} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <h2 id={headingId} className="min-w-0 font-semibold break-words">
            {name}
          </h2>
          <Badge tone={look.tone} icon={look.icon}>
            {t(`plan.status.${plan.status}`)}
          </Badge>
          {plan.is_default ? (
            <Badge tone="info" icon={StarIcon}>
              {t('plan.default')}
            </Badge>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          {may.edit ? button('edit', onEdit) : null}
          {may.publish ? button('publish', () => onAsk('publish')) : null}
          {may.unpublish ? button('unpublish', () => onAsk('unpublish')) : null}
          {may.makeDefault ? button('makeDefault', () => onAsk('makeDefault')) : null}
          {may.dropDefault ? button('dropDefault', () => onAsk('dropDefault')) : null}
          {may.duplicate ? button('duplicate', () => onRun('duplicate')) : null}
          {may.archive ? button('archive', () => onAsk('archive')) : null}
          {may.restore ? button('restore', () => onRun('restore')) : null}
        </div>
      </div>
      <p className="text-sm text-muted-foreground">
        {t(`plan.status_text.${plan.status}`)}
        {plan.status === 'PUBLISHED' && plan.published_at ? ` ${t('plan.published_at', { date: dates.instant(plan.published_at) })}` : null}
      </p>
      <dl className="flex flex-col gap-2">
        <Row label={t('plan.applies_to')}>
          <ul className="flex flex-col gap-1">
            {audience(plan.audience).map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        </Row>
        <Row label={t('plan.tasks')}>
          <RulePath lines={plan.lines} lookups={lookups.rule} request={NO_REQUEST} />
        </Row>
      </dl>
    </article>
  );
}
