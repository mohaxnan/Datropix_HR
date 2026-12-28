import { ArrowRightIcon, ClipboardListIcon, PlusIcon, WorkflowIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { Notice } from '@/modules/approvals/approvalsUi';
import { EXIT_EVENT, EXIT_PLANS_PATH } from '../exitPlans/planModel';
import { useTasksTranslation } from '../useTasksTranslation';
import { RuleFailure } from './RuleDialog';
import { RuleList } from './RuleList';
import { useRuleAdmin } from './useRuleAdmin';

/** `/tasks/rules` (spec 11 §7) — «when this happens, if this is true, open these tasks». */
export function RulesPage() {
  const { t } = useTasksTranslation();
  const { can } = usePermissions();
  const allowed = can(PERMISSION.taskRuleManage);
  return (
    <>
      <Link href="/admin/settings" className="mb-2 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('rule.back')}
      </Link>
      {allowed ? (
        <Rules />
      ) : (
        <>
          <PageHeader title={t('rule.title')} />
          <DeniedState title={t('rule.denied')} headingLevel={2} />
        </>
      )}
    </>
  );
}

function Rules() {
  const { t, i18n } = useTasksTranslation();
  const admin = useRuleAdmin();
  const { can } = usePermissions();
  const { state } = admin;
  const ready = state.status === 'ready';
  const add = (
    <Button type="button" onClick={() => admin.open(null)}>
      <PlusIcon aria-hidden="true" />
      {t('rule.add')}
    </Button>
  );
  const later = ready ? state.data.events.filter((event) => !event.available && event.code !== EXIT_EVENT && i18n.exists(`rule.event.${event.code}`, { ns: 'tasks' })) : [];
  return (
    <>
      <PageHeader title={t('rule.title')} subtitle={t('rule.subtitle')} actions={ready && state.data.items.length > 0 ? add : undefined} />
      <Notice text={admin.notice} />
      {admin.failure ? <RuleFailure failure={admin.failure} onReload={admin.reload} /> : null}
      {state.status === 'loading' ? <LoadingState lines={6} label={t('rule.loading')} /> : null}
      {state.status === 'failed' ? (
        state.failure.kind === 'denied' ? (
          <DeniedState title={t('rule.denied')} headingLevel={2} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={admin.reload} headingLevel={2} />
        )
      ) : null}
      {ready ? (
        <div className="flex flex-col gap-6">
          <p className="text-sm text-muted-foreground">
            {t('rule.new_only')}{' '}
            {can(PERMISSION.approvalsTypeManage) ? (
              <Link href={APPROVALS_PATHS.types} className="text-primary underline-offset-4 hover:underline">
                {t('rule.by_type')}
              </Link>
            ) : null}
          </p>
          {state.data.items.length === 0 ? (
            <EmptyState icon={WorkflowIcon} title={t('rule.empty')} description={t('rule.empty_text')} action={add} headingLevel={2} />
          ) : (
            <RuleList
              rules={state.data.items}
              events={state.data.events}
              lookups={admin.lookups}
              headingLevel={2}
              savingId={admin.savingId}
              onEdit={admin.open}
              onToggle={(rule) => void admin.toggle(rule)}
            />
          )}
          {/* The exit event belongs to the exit plans: one leaver gets one plan, not every rule that matches. */}
          <section aria-labelledby="rules-exit-plans" className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-border p-4">
            <div className="min-w-0">
              <h2 id="rules-exit-plans" className="mb-1 text-sm font-semibold">
                {t('plan.title')}
              </h2>
              <p className="text-sm text-muted-foreground">{t('plan.from_rules')}</p>
            </div>
            <Button asChild variant="outline">
              <Link href={EXIT_PLANS_PATH}>
                <ClipboardListIcon aria-hidden="true" />
                {t('plan.open_page')}
              </Link>
            </Button>
          </section>
          {later.length > 0 ? (
            <section aria-labelledby="rules-later" className="rounded-card border border-border p-4">
              <h2 id="rules-later" className="mb-1 text-sm font-semibold">
                {t('rule.later_title')}
              </h2>
              <p className="mb-2 text-sm text-muted-foreground">{t('rule.later_text')}</p>
              <ul className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
                {later.map((event) => (
                  <li key={event.code}>{t(`rule.event.${event.code}`)}</li>
                ))}
              </ul>
            </section>
          ) : null}
        </div>
      ) : null}
      {admin.dialogNode}
    </>
  );
}
