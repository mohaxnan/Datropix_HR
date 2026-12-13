import { ListTodoIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { tasksApi } from '@/modules/tasks/tasksApi';
import { useTasksTranslation } from '@/modules/tasks/useTasksTranslation';
import { TodayCard, linkClasses } from './todayUi';

/**
 * Today board tiles of spec 11 §9.1: «مهام متأخرة (n)» and «غير مُسندة لشخص (n)» over the caller's
 * reach (`all_*` of `GET /v1/tasks/summary`), each a link to the filtered `/tasks`. Shown only to holders
 * of `tasks.task.read`; the server answers `all_*` null without it, and the card then hides itself.
 */
export function TasksCard({ refreshKey, className }: { refreshKey: number; className?: string }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const mayRead = usePermissions().can('tasks.task.read');
  const { state, reload } = useApiLoad(() => tasksApi.summary(client), [client, refreshKey]);
  if (!mayRead) return null;
  if (state.status === 'ready' && (state.data.all_overdue === null || state.data.all_overdue === undefined)) return null;
  return (
    <TodayCard
      id="tasks"
      title={t('today.title')}
      icon={ListTodoIcon}
      state={state}
      onRetry={reload}
      className={className}
      isEmpty={(d) => !d.all_overdue && !d.all_pool}
      emptyText={t('today.empty')}
      viewAll={{ href: '/tasks?tab=all', label: t('today.open_all') }}
    >
      {(d) => (
        <ul className="grid grid-cols-2 gap-3">
          <Tile href="/tasks?tab=all&due=OVERDUE" label={t('today.overdue')} count={d.all_overdue ?? 0} danger />
          <Tile href="/tasks?tab=all&pool=1" label={t('today.pool')} count={d.all_pool ?? 0} />
        </ul>
      )}
    </TodayCard>
  );
}

function Tile({ href, label, count, danger = false }: { href: string; label: string; count: number; danger?: boolean }) {
  return (
    <li>
      <Link
        href={href}
        className={cn(
          linkClasses,
          'flex flex-col gap-1 rounded-card border p-3 no-underline hover:no-underline',
          danger && count > 0 ? 'border-danger-border bg-danger-bg text-danger-fg' : 'border-border bg-muted text-foreground',
        )}
      >
        <span className="text-2xl font-semibold tabular-nums">{count}</span>
        <span className="text-sm">{label}</span>
      </Link>
    </li>
  );
}
