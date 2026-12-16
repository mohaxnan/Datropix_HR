import type { ApiClient } from '@datropix/api-client';
import { RefreshCwIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { RequestProgress, RequestRuns } from './admin/RunLog';
import { moduleRecordType } from './admin/ruleModel';
import { tasksApi } from './tasksApi';
import { taskHref } from './tasksModel';
import type { TaskListItem, TaskRecordLink, TaskView } from './tasksTypes';
import { ClosureChip, SourceText, StateBadge, TaskFlags, useAssigneeText, useTaskTitle } from './tasksUi';
import { useTasksTranslation } from './useTasksTranslation';

const LIMIT = 100;

interface Opened {
  items: TaskListItem[];
  more: boolean;
  /** ALL = everyone's tasks in the caller's reach; MINE = only his own (no `tasks.task.read`). */
  view: TaskView;
}

/** The tasks of the request itself and of the record it is about (a leave's tasks hang on the leave). */
async function loadTasks(client: ApiClient, links: readonly TaskRecordLink[], view: TaskView): Promise<ClientResult<Opened>> {
  const items: TaskListItem[] = [];
  let more = false;
  let response = new Response();
  for (const link of links) {
    const page = await tasksApi.list(client, { view, record_type: link.type, record_id: link.id, include_closed: true, limit: LIMIT });
    if (view === 'ALL' && page.response.status === 403) return loadTasks(client, links, 'MINE');
    if (!page.data) return { error: page.error, response: page.response };
    items.push(...page.data.items);
    more ||= page.data.page.has_more;
    response = page.response;
  }
  return { data: { items, more, view }, response };
}

/**
 * On an approved request: the tasks it opened, whom each is for and where it stands. Someone who may not
 * read other people's tasks sees his own only, and is told so.
 */
export function RequestTasks({ request, module }: { request: ApprovalRequest; module: string | null }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const assignee = useAssigneeText();
  const title = useTaskTitle();
  const recordType = moduleRecordType(module);
  const view: TaskView = can(PERMISSION.taskRead) ? 'ALL' : 'MINE';
  const load = useApiLoad(() => {
    const links: TaskRecordLink[] = [{ type: 'REQUEST', id: request.id }];
    if (recordType && request.entity_ref) links.push({ type: recordType, id: request.entity_ref });
    return loadTasks(client, links, view);
  }, [client, request.id, request.entity_ref, recordType, view]);
  const { state } = load;
  const [refresh, setRefresh] = useState(0);
  // A request withdrawn after its approval: shown only when it had opened something.
  if (request.status !== 'APPROVED' && !(state.status === 'ready' && state.data.items.length > 0)) return null;

  return (
    <section aria-labelledby="request-tasks" className="mt-6 rounded-card border border-border bg-card p-4 sm:p-6">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <h2 id="request-tasks" className="text-base font-semibold">
          {t('opened.title')}
        </h2>
        <Button
          type="button"
          size="sm"
          variant="ghost"
          onClick={() => {
            load.reload();
            setRefresh((n) => n + 1);
          }}
        >
          <RefreshCwIcon aria-hidden="true" />
          {t('opened.refresh')}
        </Button>
      </div>
      <RequestProgress requestId={request.id} refresh={refresh} />
      {state.status === 'loading' ? <LoadingState lines={2} label={t('page.loading')} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={load.reload} headingLevel={3} /> : null}
      {state.status === 'ready' ? (
        <>
          {state.data.items.length === 0 ? (
            <p className="text-sm">{t(state.data.view === 'ALL' ? 'opened.none' : 'opened.none_mine')}</p>
          ) : (
            <ul className="flex flex-col divide-y divide-border">
              {state.data.items.map((task) => (
                <li key={task.id} className="flex flex-col gap-1.5 py-3 first:pt-0 last:pb-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <Link href={taskHref(task.id)} className="font-medium text-primary underline-offset-4 hover:underline">
                      {title(task)}
                    </Link>
                    <StateBadge state={task.state} />
                    {task.closed_as ? <ClosureChip closedAs={task.closed_as} /> : null}
                    <TaskFlags task={task} />
                  </div>
                  <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground">
                    <span>{t('rule.for', { who: assignee(task) })}</span>
                    {task.due_on ? <span>{t('opened.due', { date: dates.civil(task.due_on) })}</span> : null}
                    {task.source === 'MANUAL' ? <SourceText source="MANUAL" /> : null}
                  </p>
                </li>
              ))}
            </ul>
          )}
          {state.data.items.length > 0 && state.data.view === 'MINE' ? <p className="mt-3 text-xs text-muted-foreground">{t('opened.mine_only')}</p> : null}
          {state.data.more ? <p className="mt-3 text-xs text-muted-foreground">{t('opened.more', { count: LIMIT })}</p> : null}
          {can(PERMISSION.taskRuleManage) && can(PERMISSION.approvalsTypeManage) ? (
            <p className="mt-3 text-sm">
              <Link href={APPROVALS_PATHS.type(request.request_type_id, 'after')} className="text-primary underline-offset-4 hover:underline">
                {t('opened.settings')}
              </Link>
            </p>
          ) : null}
        </>
      ) : null}
      {can(PERMISSION.taskRuleManage) ? <RequestRuns requestId={request.id} refresh={refresh} /> : null}
    </section>
  );
}
