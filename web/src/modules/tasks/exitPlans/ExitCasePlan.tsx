import { useId } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { usePick } from '@/modules/approvals/approvalsUi';
import { RunBody, RunProgress } from '../admin/RunLog';
import { tasksApi } from '../tasksApi';
import { useTasksTranslation } from '../useTasksTranslation';
import { EXIT_PLANS_PATH, exitPlansApi } from './planModel';

/**
 * On a settlement that an exit case made: which exit plan ran for the case and the tasks it opened.
 * - Without `eos.exit.read` nothing is shown at all: not that a case exists, not the name of a plan.
 * - The plan and its tasks come from the run log (`GET /v1/task-rule-runs?source_ref=<case>`), which needs
 *   `tasks.rule.manage`; whoever lacks it is told so and sees no plan.
 * - A settlement made without an exit case (the calculator) shows nothing.
 */
export function ExitCasePlan({ settlementId, employeeId }: { settlementId: string; employeeId: string }) {
  const { can } = usePermissions();
  return can(PERMISSION.eosExitRead) ? <CasePlan settlementId={settlementId} employeeId={employeeId} /> : null;
}

function CasePlan({ settlementId, employeeId }: { settlementId: string; employeeId: string }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const headingId = useId();
  const cases = useApiLoad(() => exitPlansApi.casesOf(client, employeeId), [client, employeeId]);
  // The server may still refuse (the permissions of the session are not known yet): then nothing is shown.
  if (cases.state.status === 'failed' && cases.state.failure.kind === 'denied') return null;
  const found = cases.state.status === 'ready' ? cases.state.data.items.find((item) => item.settlement_id === settlementId) : undefined;
  if (cases.state.status === 'ready' && !found) return null;
  const mayManage = can(PERMISSION.taskRuleManage);
  return (
    <section aria-labelledby={headingId} className="mt-6 flex flex-col gap-3 rounded-card border border-border p-4 print:hidden">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id={headingId} className="text-base font-semibold">
          {t('plan.case.title')}
        </h2>
        {mayManage ? (
          <Link href={EXIT_PLANS_PATH} className="text-sm text-primary underline-offset-4 hover:underline">
            {t('plan.case.manage')}
          </Link>
        ) : null}
      </div>
      {cases.state.status === 'loading' ? <LoadingState lines={2} label={t('plan.case.loading')} /> : null}
      {cases.state.status === 'failed' ? <Failed onRetry={cases.reload} /> : null}
      {found ? mayManage ? <CaseRuns caseId={found.id} cancelled={found.status === 'CANCELLED'} /> : <p className="text-sm text-muted-foreground">{t('plan.case.needs_right')}</p> : null}
    </section>
  );
}

function Failed({ onRetry }: { onRetry: () => void }) {
  const { t } = useTasksTranslation();
  return (
    <p role="alert" className="flex flex-wrap items-center gap-2 text-sm text-danger-fg">
      {t('plan.case.failed')}
      <Button type="button" size="sm" variant="outline" onClick={onRetry}>
        {t('plan.case.retry')}
      </Button>
    </p>
  );
}

function CaseRuns({ caseId, cancelled }: { caseId: string; cancelled: boolean }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const runs = useApiLoad(() => tasksApi.ruleRuns(client, { source_ref: caseId, limit: 50 }), [client, caseId]);
  if (runs.state.status === 'loading') return <LoadingState lines={2} label={t('plan.case.loading')} />;
  if (runs.state.status === 'failed') {
    return runs.state.failure.kind === 'denied' ? <p className="text-sm text-muted-foreground">{t('plan.case.needs_right')}</p> : <Failed onRetry={runs.reload} />;
  }
  const items = runs.state.data.items;
  if (items.length === 0) return <p className="text-sm">{t('plan.case.none')}</p>;
  return (
    <ul className="flex flex-col gap-4">
      {items.map((run) => (
        <li key={run.id} className="flex flex-col gap-2">
          <p className="text-sm font-medium">{t('plan.case.ran', { plan: pick(run.rule.name_ar, run.rule.name_en), date: dates.instant(run.created_at) })}</p>
          <p className="text-sm text-muted-foreground">{t(cancelled ? 'plan.case.frozen_cancelled' : 'plan.case.frozen')}</p>
          <RunProgress run={run} />
          <RunBody run={run} />
        </li>
      ))}
    </ul>
  );
}
