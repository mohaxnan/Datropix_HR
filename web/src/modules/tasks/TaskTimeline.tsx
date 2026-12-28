import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { shortRef } from '@/modules/approvals/approvalsForms';
import { LoadMore, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { tasksApi } from './tasksApi';
import { TASK_PRIORITIES, TASK_STATES, type TaskEvent, type TaskSource } from './tasksTypes';
import { useMemberText, useRuleLabel } from './tasksUi';
import { useTasksTranslation } from './useTasksTranslation';

const DATE = /^\d{4}-\d{2}-\d{2}$/;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/**
 * «السجل الزمني» (spec 11 §3.1): who did what and when, oldest first. `from_value` / `to_value` carry
 * codes, dates or ids only (contract): dates and known codes are shown in words; people and role pools by
 * name (`from_person` / `to_person` / `from_role` / `to_role`), any other id as a short reference.
 */
export function TaskTimeline({ taskId, source, refreshKey }: { taskId: string; source?: TaskSource | null; refreshKey: number }) {
  const { t, i18n } = useTasksTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const member = useMemberText();
  const ruleLabel = useRuleLabel();
  const pick = usePick();
  const list = usePaged((cursor) => tasksApi.events(client, taskId, cursor), [client, taskId, refreshKey]);
  const headingId = `task-${taskId}-timeline`;

  const value = (raw: string | null): string => {
    if (!raw) return t('timeline.nothing');
    if (DATE.test(raw)) return dates.civil(raw);
    if ((TASK_STATES as readonly string[]).includes(raw)) return t(`state.${raw}`);
    if ((TASK_PRIORITIES as readonly string[]).includes(raw)) return t(`priority.${raw}`);
    if (UUID.test(raw)) return t('people.member', { ref: shortRef(raw) });
    const proof = `proof_state.${raw}`;
    return i18n.exists(proof, { ns: 'tasks' }) ? t(proof) : raw;
  };

  /** A moved-from / moved-to value: the person's or the role's name when the server resolved it (G5). */
  const side = (raw: string | null, person: TaskEvent['from_person'], role: TaskEvent['from_role']): string => {
    if (person) return member(person);
    if (role) return pick(role.name_ar, role.name_en);
    return value(raw);
  };

  const actor = (event: TaskEvent): string => {
    if (event.actor) return member(event.actor);
    if (event.rule) return ruleLabel(event.rule, source);
    return t('creator.system');
  };

  return (
    <details className="group rounded-card border border-border">
      <summary className="flex min-h-(--control-height) cursor-pointer items-center px-3 text-base font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <h3 id={headingId} className="text-base font-semibold">
          {t('timeline.title')}
        </h3>
      </summary>
      <div className="flex flex-col gap-3 p-3">
        {list.state.status === 'loading' ? (
          <LoadingState lines={2} />
        ) : list.state.status === 'failed' ? (
          <ApiFailureState failure={list.state.failure} onRetry={list.reload} headingLevel={3} />
        ) : list.items.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('timeline.empty')}</p>
        ) : (
          <ol aria-labelledby={headingId} className="flex flex-col gap-2 border-s border-border ps-3">
            {list.items.map((event) => (
              <li key={event.id} className="flex flex-col gap-0.5 text-sm">
                <span>
                  {t(`timeline.kind.${event.kind}`, {
                    from: side(event.from_value, event.from_person, event.from_role),
                    to: side(event.to_value, event.to_person, event.to_role),
                  })}
                </span>
                <span className="text-xs text-muted-foreground">
                  {actor(event)} · {dates.instant(event.at)}
                </span>
                {event.reason ? <span className="text-xs">{t('timeline.reason', { reason: event.reason })}</span> : null}
              </li>
            ))}
          </ol>
        )}
        <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      </div>
    </details>
  );
}
