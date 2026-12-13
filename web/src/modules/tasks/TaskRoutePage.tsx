import { type ReactNode, useRef } from 'react';
import { Link, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { TaskDetail } from './TaskDetail';
import { tasksApi } from './tasksApi';
import type { Task } from './tasksTypes';
import { useTasksTranslation } from './useTasksTranslation';

const TASK_PATH = /^\/tasks\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\/?$/i;

/** The task id of `/tasks/<id>`, or null. */
export function taskIdFromPath(pathname: string): string | null {
  return TASK_PATH.exec(pathname)?.[1]?.toLowerCase() ?? null;
}

/**
 * `/tasks/:id` — the full task page (phones, deep links, notifications). 404 and «out of reach» look the
 * same (no hint the task exists, spec 11 §3.2); 403 = denied.
 */
export function TaskRoutePage() {
  const { t } = useTasksTranslation();
  const taskId = taskIdFromPath(usePathname());
  const client = useApiClient();
  const load = useApiLoad(() => tasksApi.get(client, taskId ?? ''), [client, taskId]);
  // A reload keeps showing the last task (actions keep their success notice) instead of a skeleton.
  const last = useRef<Task | null>(null);
  if (load.state.status === 'ready') last.current = load.state.data;

  const frame = (body: ReactNode) => (
    <>
      <nav aria-label={t('page.breadcrumb')} className="mb-4 text-sm">
        <Link href="/tasks" className="text-primary underline-offset-4 hover:underline">
          {t('page.back')}
        </Link>
      </nav>
      {body}
    </>
  );
  const withTitle = (body: ReactNode) =>
    frame(
      <>
        <PageHeader title={t('page.title')} />
        {body}
      </>,
    );

  if (!taskId) {
    return withTitle(<EmptyState title={t('notfound.title')} description={t('notfound.text')} headingLevel={2} />);
  }
  if (load.state.status === 'failed' && !last.current) {
    const failure = load.state.failure;
    return withTitle(
      failure.kind === 'denied' ? (
        <DeniedState title={t('denied.task')} headingLevel={2} />
      ) : failure.code === 'NOT_FOUND' ? (
        <EmptyState title={t('notfound.title')} description={t('notfound.text')} headingLevel={2} />
      ) : (
        <ApiFailureState failure={failure} onRetry={load.reload} headingLevel={2} />
      ),
    );
  }
  const task = load.state.status === 'ready' ? load.state.data : last.current;
  if (!task) return withTitle(<LoadingState lines={6} label={t('page.loading_task')} />);
  return frame(<TaskDetail task={task} headingLevel={1} onChanged={load.setData} onReload={load.reload} />);
}
