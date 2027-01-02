import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { useTaskTitle } from '../tasksUi';
import { companyTasksApi } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

/** On a request that waits: the tasks its approval will open, and for whom. Once it is approved, `RequestTasks` shows them. */
export function UpcomingTasks({ request }: { request: ApprovalRequest }) {
  const words = useCompanyTasksWords();
  const { t } = words;
  const client = useApiClient();
  const { can } = usePermissions();
  const manages = can(PERMISSION.taskRuleManage);
  const pick = usePick();
  const title = useTaskTitle();
  // The path is chosen anew when a request is sent again.
  const { state, reload } = useApiLoad(() => companyTasksApi.afterApproval(client, request.id), [client, request.id, request.status, request.current_step]);
  if (state.status === 'ready' && !state.data.waiting) return null;
  return (
    <section aria-labelledby="upcoming-tasks" className="mt-6 rounded-card border border-border bg-card p-4 sm:p-6">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <h2 id="upcoming-tasks" className="text-base font-semibold">
          {t('coming.title')}
        </h2>
        {manages && can(PERMISSION.approvalsTypeManage) ? (
          <Link href={APPROVALS_PATHS.type(request.request_type_id, 'paths')} className="text-sm text-primary underline-offset-4 hover:underline">
            {t('coming.settings')}
          </Link>
        ) : null}
      </div>
      {state.status === 'loading' ? <LoadingState lines={2} label={t('coming.loading')} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' ? (
        state.data.items.length === 0 ? (
          // A list that is not whole is never called empty, and the reason is not said.
          <p className="text-sm text-muted-foreground">{t(state.data.withheld ? 'coming.withheld' : 'coming.none')}</p>
        ) : (
          <>
            <p className="mb-3 text-sm text-muted-foreground">{t('coming.text')}</p>
            <ul className="flex flex-col divide-y divide-border">
              {state.data.items.map((task, index) => {
                const missing = manages ? words.missing(task.doer) : null;
                return (
                  <li key={index} className="flex flex-col gap-1 py-3 text-sm first:pt-0 last:pb-0">
                    <span className="font-medium wrap-anywhere">{title({ title: pick(task.title_ar, task.title_en), title_key: task.title_key, subject: request.subject })}</span>
                    <span className="flex flex-wrap gap-x-4 gap-y-1 text-muted-foreground">
                      <span>{(manages ? null : words.receiver(task.doer)) ?? words.doer(task.doer)}</span>
                      {/* A wait is counted from the task before it, not from the approval. */}
                      {task.after_another ? <span>{t(task.conditional ? 'coming.conditional' : 'coming.after_another')}</span> : <span>{words.due(task.due_days)}</span>}
                    </span>
                    {missing ? <span className="text-xs text-warning-fg">{missing}</span> : null}
                  </li>
                );
              })}
            </ul>
            {state.data.withheld ? <p className="mt-3 text-sm text-muted-foreground">{t('coming.withheld')}</p> : null}
          </>
        )
      ) : null}
    </section>
  );
}
