import { ChevronDownIcon, GripVerticalIcon } from 'lucide-react';
import { type DragEvent, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Field, Select } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { AnswerCardDialog } from './TaskAnswers';
import { ConfirmDialog, ReasonDialog, STALE_KEY, knownFailureKey } from './TaskDialogs';
import { tasksApi } from './tasksApi';
import {
  BOARD_COLUMNS,
  type BoardColumn,
  type BoardGrouping,
  moveOutcome,
  moveTargets,
  recordHref,
  taskHref,
} from './tasksModel';
import { TASK_PRIORITIES, type Task, type TaskListItem } from './tasksTypes';
import { ClosureChip, PriorityText, StateBadge, TaskFlags, useAssigneeText, useEmployeeText, useTaskTitle } from './tasksUi';
import { useTasksTranslation } from './useTasksTranslation';

export interface BoardMessage {
  tone: 'success' | 'danger';
  text: string;
  /** «فتح السجل» next to a refused move of a record-proven task. */
  href?: string | null;
}

/**
 * Board view (spec 11 §2). Columns by state (default), priority or assignee. In the state grouping a card
 * can be dragged to another column (= the action of §3.2) — and every card also has a «نقل إلى» menu, so
 * drag is never the only way (WCAG 2.5.7). Phones (narrow) see one column at a time and no drag.
 */
export function TaskBoard({
  items,
  doneItems,
  grouping,
  onGrouping,
  allowAssigneeGrouping,
  wide,
  olderHref,
  onUpdated,
  onStale,
  onMessage,
}: {
  items: readonly TaskListItem[];
  /** DONE tasks of the last 14 days (state grouping only). */
  doneItems: readonly TaskListItem[];
  grouping: BoardGrouping;
  onGrouping: (grouping: BoardGrouping) => void;
  allowAssigneeGrouping: boolean;
  wide: boolean;
  olderHref: string;
  onUpdated: (task: Task) => void;
  /** The board no longer shows what the server holds. */
  onStale: () => void;
  onMessage: (message: BoardMessage) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const assigneeText = useAssigneeText();
  const title = useTaskTitle();
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const [waitFor, setWaitFor] = useState<TaskListItem | null>(null);
  const [confirmDone, setConfirmDone] = useState<TaskListItem | null>(null);
  const [answer, setAnswer] = useState<TaskListItem | null>(null);
  const [busy, setBusy] = useState(false);
  const [mobileColumn, setMobileColumn] = useState<string>('OPEN');

  const columns: Array<{ key: string; label: string; items: TaskListItem[] }> =
    grouping === 'state'
      ? BOARD_COLUMNS.map((column) => ({
          key: column,
          label: t(`state.${column}`),
          items: column === 'DONE' ? [...doneItems] : items.filter((item) => item.state === column),
        }))
      : grouping === 'priority'
        ? [...TASK_PRIORITIES].reverse().map((priority) => ({
            key: priority,
            label: t(`priority.${priority}`),
            items: items.filter((item) => item.priority === priority),
          }))
        : groupByAssignee(items, assigneeText);

  async function act(item: TaskListItem, action: 'start' | 'done') {
    setBusy(true);
    const outcome = await callApi(() => tasksApi.action(client, item.id, action, { version: item.version }));
    setBusy(false);
    setConfirmDone(null);
    if (!outcome.ok) {
      const known = knownFailureKey(outcome.failure);
      onMessage({
        tone: 'danger',
        text: known ? t(known) : t('err.generic'),
        href: known === 'err.NEEDS_PROOF' && item.record ? recordHref(item.record, item.subject?.id) : null,
      });
      if (knownFailureKey(outcome.failure) === STALE_KEY) onStale();
      return;
    }
    onUpdated(outcome.data);
    onMessage({ tone: 'success', text: t(action === 'start' ? 'notice.moved_progress' : 'notice.done') });
  }

  function move(item: TaskListItem, to: BoardColumn) {
    const outcome = moveOutcome(item, to);
    switch (outcome.kind) {
      case 'start':
        void act(item, 'start');
        return;
      case 'wait':
        setWaitFor(item);
        return;
      case 'answer':
        setAnswer(item);
        return;
      case 'done':
        if (outcome.confirmUnticked) setConfirmDone(item);
        else void act(item, 'done');
        return;
      case 'refused':
        onMessage({
          tone: 'danger',
          text: t(`board.refused.${outcome.reason}`),
          href: outcome.reason === 'needs_proof' && item.record ? recordHref(item.record, item.subject?.id) : null,
        });
        return;
      default:
    }
  }

  function onDrop(event: DragEvent, column: string) {
    event.preventDefault();
    setOver(null);
    const id = event.dataTransfer.getData('text/plain') || dragging;
    setDragging(null);
    const item = items.find((x) => x.id === id);
    if (item && (BOARD_COLUMNS as readonly string[]).includes(column)) move(item, column as BoardColumn);
  }

  const dragEnabled = wide && grouping === 'state';
  const current = columns.find((c) => c.key === mobileColumn) ?? columns[0];
  const shown = wide ? columns : current ? [current] : [];

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-end gap-3">
        <Field label={t('board.grouping')} className="w-48">
          {(control) => (
            <Select {...control} value={grouping} onChange={(e) => onGrouping(e.target.value as BoardGrouping)}>
              <option value="state">{t('board.group.state')}</option>
              <option value="priority">{t('board.group.priority')}</option>
              {allowAssigneeGrouping ? <option value="assignee">{t('board.group.assignee')}</option> : null}
            </Select>
          )}
        </Field>
        {!wide ? (
          <div role="group" aria-label={t('board.column_picker')} className="flex flex-wrap gap-1">
            {columns.map((column) => (
              <Button
                key={column.key}
                type="button"
                size="sm"
                variant={shown[0]?.key === column.key ? 'secondary' : 'ghost'}
                aria-pressed={shown[0]?.key === column.key}
                onClick={() => setMobileColumn(column.key)}
              >
                {t('board.column_count', { label: column.label, n: column.items.length })}
              </Button>
            ))}
          </div>
        ) : null}
      </div>
      {dragEnabled ? <p className="text-xs text-muted-foreground">{t('board.drag_hint')}</p> : null}
      <div className={cn('grid gap-3', wide ? 'grid-cols-4' : 'grid-cols-1')}>
        {shown.map((column) => (
          <section
            key={column.key}
            aria-labelledby={`board-col-${column.key}`}
            data-testid={`board-column-${column.key}`}
            onDragOver={dragEnabled ? (event) => {
              event.preventDefault();
              setOver(column.key);
            } : undefined}
            onDragLeave={dragEnabled ? () => setOver((current) => (current === column.key ? null : current)) : undefined}
            onDrop={dragEnabled ? (event) => onDrop(event, column.key) : undefined}
            className={cn(
              'flex min-w-0 flex-col gap-2 rounded-card border border-border bg-muted/40 p-2',
              over === column.key ? 'ring-2 ring-ring' : undefined,
            )}
          >
            <h3 id={`board-col-${column.key}`} className="flex items-center justify-between px-1 text-sm font-semibold">
              <span>{column.label}</span>
              <span className="tabular-nums text-muted-foreground">{column.items.length}</span>
            </h3>
            {column.items.length === 0 ? <p className="px-1 py-4 text-center text-xs text-muted-foreground">{t('board.empty_column')}</p> : null}
            <ul className="flex flex-col gap-2">
              {column.items.map((item) => (
                <li
                  key={item.id}
                  draggable={dragEnabled && moveTargets(item).length > 0}
                  onDragStart={(event) => {
                    event.dataTransfer.setData('text/plain', item.id);
                    event.dataTransfer.effectAllowed = 'move';
                    setDragging(item.id);
                  }}
                  onDragEnd={() => setDragging(null)}
                  className={cn('rounded-card border border-border bg-card p-3', dragging === item.id ? 'opacity-60' : undefined)}
                >
                  <BoardCard item={item} titleText={title(item)} busy={busy} onMove={(to) => move(item, to)} draggable={dragEnabled} />
                </li>
              ))}
            </ul>
            {grouping === 'state' && column.key === 'DONE' ? (
              <Link href={olderHref} className="px-1 text-xs font-medium text-primary underline-offset-4 hover:underline">
                {t('board.older')}
              </Link>
            ) : null}
          </section>
        ))}
      </div>
      {waitFor ? (
        <ReasonDialog
          task={waitFor}
          action="wait"
          onClose={() => setWaitFor(null)}
          onDone={(task) => {
            setWaitFor(null);
            onUpdated(task);
            onMessage({ tone: 'success', text: t('notice.wait') });
          }}
        />
      ) : null}
      {answer ? (
        <AnswerCardDialog
          taskId={answer.id}
          onClose={(stale) => {
            setAnswer(null);
            if (stale) onStale();
          }}
          onDone={(task) => {
            setAnswer(null);
            onUpdated(task);
            onMessage({ tone: 'success', text: t('notice.done') });
          }}
        />
      ) : null}
      {confirmDone ? (
        <ConfirmDialog
          title={t('dlg.done.title')}
          text={t('done.unticked')}
          confirmLabel={t('action.done')}
          busy={busy}
          onConfirm={() => void act(confirmDone, 'done')}
          onClose={() => setConfirmDone(null)}
        />
      ) : null}
    </div>
  );
}

function BoardCard({
  item,
  titleText,
  busy,
  onMove,
  draggable,
}: {
  item: TaskListItem;
  titleText: string;
  busy: boolean;
  onMove: (to: BoardColumn) => void;
  draggable: boolean;
}) {
  const { t } = useTasksTranslation();
  const employee = useEmployeeText();
  const targets = moveTargets(item);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-start gap-1">
        {draggable && targets.length ? <GripVerticalIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" /> : null}
        <Link href={taskHref(item.id)} className="min-w-0 flex-1 break-words text-sm font-medium text-primary underline-offset-4 hover:underline">
          {titleText}
        </Link>
      </div>
      {item.subject ? <p className="text-xs text-muted-foreground">{employee(item.subject)}</p> : null}
      <div className="flex flex-wrap items-center gap-1.5">
        <StateBadge state={item.state} />
        {item.closed_as ? <ClosureChip closedAs={item.closed_as} /> : null}
        <TaskFlags task={item} />
        <PriorityText priority={item.priority} />
      </div>
      {item.proof_mode === 'RECORD' && item.state !== 'DONE' ? <p className="text-xs text-muted-foreground">{t('proof.hint_record')}</p> : null}
      {item.asks_result && targets.length ? <p className="text-xs text-muted-foreground">{t('answers.hint')}</p> : null}
      {targets.length ? (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button type="button" variant="outline" size="sm" disabled={busy} aria-label={t('board.move_label', { title: titleText })}>
              {t('board.move')}
              <ChevronDownIcon aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            {targets.map((target) => (
              <DropdownMenuItem key={target} onSelect={() => onMove(target)}>
                {t(`state.${target}`)}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      ) : null}
    </div>
  );
}

function groupByAssignee(
  items: readonly TaskListItem[],
  label: (item: TaskListItem) => string,
): Array<{ key: string; label: string; items: TaskListItem[] }> {
  const groups = new Map<string, { key: string; label: string; items: TaskListItem[] }>();
  for (const item of items) {
    const key = item.in_pool ? `role:${item.pool_role?.id ?? ''}` : `person:${item.assignee?.membership_id ?? ''}`;
    const group = groups.get(key) ?? { key, label: label(item), items: [] };
    group.items.push(item);
    groups.set(key, group);
  }
  return [...groups.values()];
}
