import { ChevronDownIcon, ExternalLinkIcon, LockIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Link } from '@/app/router';
import { useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { ConfirmDialog, EditTaskDialog, ReassignDialog, ReasonDialog, STALE_KEY, knownFailureKey } from './TaskDialogs';
import { AnswerDialog, AsksFor, EarlierSteps, ResultSection } from './TaskAnswers';
import { TaskChecklist } from './TaskChecklist';
import { TaskComments } from './TaskComments';
import { TASKS_CHANGED_EVENT } from './TaskNavBadge';
import { TaskTimeline } from './TaskTimeline';
import { type SimpleAction, tasksApi } from './tasksApi';
import { type ReasonAction, formatAmount, isOpenState, proofKind, recordHref, reminderBlockedHours, taskHref } from './tasksModel';
import type { Task, TaskRecordFact } from './tasksTypes';
import {
  ClosureChip,
  Ltr,
  PriorityText,
  StateBadge,
  TaskFlags,
  useAssigneeText,
  useEmployeeText,
  useMemberText,
  useRecordName,
  useRuleLabel,
  useTaskTitle,
} from './tasksUi';
import { useTaskDirectory } from './useTaskDirectory';
import { useTasksTranslation } from './useTasksTranslation';

type Dialog =
  | { kind: 'reason'; action: ReasonAction }
  | { kind: 'reassign' }
  | { kind: 'edit' }
  | { kind: 'confirm-done' }
  | { kind: 'answer' }
  | { kind: 'stop-repeat' };

/** The repeat rule in words (G3): «شهريًا · في اليوم 1 · ينتهي بعد 5 مرات», or «تتكرر» when unknown. */
function useSeriesText() {
  const { t, i18n } = useTasksTranslation();
  const dates = useDateFormatters();
  return (series: Task['series']): string => {
    if (!series) return t('detail.repeats');
    // 2024-01-01 is a Monday: ISO weekday n → that date + n − 1.
    const weekday = (n: number) =>
      new Intl.DateTimeFormat(i18n.language, { weekday: 'long', timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, n)));
    const parts: string[] = [];
    if (series.frequency === 'EVERY_N_DAYS' && series.interval_days) parts.push(t('repeat.every_n', { n: series.interval_days }));
    else parts.push(t(`repeat.${series.frequency}`));
    if (series.frequency === 'WEEKLY' && series.weekdays.length > 0) parts.push(t('repeat.on_days', { days: series.weekdays.map(weekday).join('، ') }));
    if (series.frequency === 'MONTHLY' && series.month_day) parts.push(t('repeat.on_day', { day: series.month_day }));
    if (series.ends === 'AFTER_COUNT' && series.ends_after) parts.push(t('repeat.ends_after', { n: series.ends_after }));
    if (series.ends === 'ON_DATE' && series.ends_on) parts.push(t('repeat.ends_on_date', { date: dates.civil(series.ends_on) }));
    if (series.stopped_at) parts.push(t('repeat.stopped'));
    else if (series.next_due_on) parts.push(t('repeat.next', { date: dates.civil(series.next_due_on) }));
    return parts.join(' · ');
  };
}

/** Copies the task link; returns false when the clipboard is not available. */
async function copyLink(path: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(`${window.location.origin}${path}`);
    return true;
  } catch {
    return false;
  }
}

/**
 * The task itself (spec 11 §3): header, «كيف تُنجز هذه المهمة», linked record, details, the four people,
 * checklist, comments and timeline, with the actions the server says the caller may take (`actions`).
 * Used in the list's drawer (wide screens) and on `/tasks/:id`. `headingLevel` 1 on the page.
 */
export function TaskDetail({
  task,
  onChanged,
  onReload,
  headingLevel = 2,
}: {
  task: Task;
  onChanged: (task: Task) => void;
  /** Reload from the server (after 409 STATE_CHANGED). */
  onReload: () => void;
  headingLevel?: 1 | 2;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const pick = usePick();
  const me = useMyMembershipId();
  const title = useTaskTitle();
  const memberText = useMemberText();
  const employeeText = useEmployeeText();
  const assigneeText = useAssigneeText();
  const recordName = useRecordName();
  const directory = useTaskDirectory();
  const seriesText = useSeriesText();
  const ruleLabel = useRuleLabel();
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [timelineKey, setTimelineKey] = useState(0);

  const actions = task.actions;
  const open = isOpenState(task.state);
  const toldOnly = task.result_only === true;
  const asks = (task.result_fields?.length ?? 0) > 0;
  // The server takes the answers only when every item is ticked.
  const mayFinish = actions.done && !(asks && task.checklist_done < task.checklist_total);
  const kind = proofKind(task);
  const record = task.record_summary;
  const href = task.record ? recordHref(task.record, task.subject?.id) : null;
  const recordLabel = task.record ? recordName(task.record.type, record?.access ? record.number : null) : null;
  const blockedHours = reminderBlockedHours(task.last_reminded_at);
  const H = headingLevel === 1 ? 'h1' : 'h2';
  // The checklist may be changed by the creator or the assignee (contract). `actions` has no own flag for
  // it: the assignee's actions (start / done / wait) or the creator's edit tell who the caller is.
  const isPartyToTask =
    (!!me && (task.creator?.membership_id === me || task.assignee?.membership_id === me)) ||
    actions.start ||
    actions.done ||
    actions.wait ||
    actions.edit;

  function changed(next: Task, noticeKey: string) {
    setDialog(null);
    setFailure(null);
    setNotice(t(noticeKey));
    setTimelineKey((n) => n + 1);
    window.dispatchEvent(new Event(TASKS_CHANGED_EVENT));
    onChanged(next);
  }

  async function run(action: SimpleAction, noticeKey: string) {
    setBusy(true);
    setFailure(null);
    setNotice(null);
    const outcome = await callApi(() => tasksApi.action(client, task.id, action, { version: task.version }));
    setBusy(false);
    if (!outcome.ok) {
      setDialog(null);
      setFailure(outcome.failure);
      if (knownFailureKey(outcome.failure) === STALE_KEY) onReload();
      return;
    }
    changed(outcome.data, noticeKey);
  }

  async function stopRepeat() {
    if (!task.series_id) return;
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => tasksApi.stopSeries(client, task.series_id!));
    setBusy(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    setDialog(null);
    setNotice(t('notice.series_stopped'));
    setTimelineKey((n) => n + 1);
  }

  function onDone() {
    if (asks) setDialog({ kind: 'answer' });
    else if (task.checklist_done < task.checklist_total) setDialog({ kind: 'confirm-done' });
    else void run('done', 'notice.done');
  }

  // ── Primary action (spec 11 §3.2): take → open the record (Rule P) → mark done → start.
  const primaryKey: 'take' | 'record' | 'done' | 'start' | null = actions.take
    ? 'take'
    : open && kind === 'record' && href
      ? 'record'
      : mayFinish && kind === 'self'
        ? 'done'
        : actions.start
          ? 'start'
          : null;
  const primary: ReactNode = primaryKey === 'take' ? (
    <Button type="button" disabled={busy} onClick={() => void run('take', 'notice.taken')}>
      {t('action.take')}
    </Button>
  ) : primaryKey === 'record' && href ? (
    <Button asChild>
      <Link href={href}>
        <ExternalLinkIcon aria-hidden="true" />
        {t('action.open_record', { record: recordLabel })}
      </Link>
    </Button>
  ) : primaryKey === 'done' ? (
    <Button type="button" disabled={busy} onClick={onDone}>
      {t('action.done')}
    </Button>
  ) : primaryKey === 'start' ? (
    <Button type="button" disabled={busy} onClick={() => void run('start', 'notice.started')}>
      {t('action.start')}
    </Button>
  ) : null;

  const menu: Array<{ key: string; label: string; onSelect: () => void; danger?: boolean; disabled?: boolean }> = [];
  if (actions.start && primaryKey !== 'start')
    menu.push({ key: 'start', label: t('action.start'), onSelect: () => void run('start', 'notice.started') });
  if (mayFinish && kind === 'self' && primaryKey !== 'done')
    menu.push({ key: 'done', label: t('action.done'), onSelect: onDone });
  if (actions.wait) menu.push({ key: 'wait', label: t('action.wait'), onSelect: () => setDialog({ kind: 'reason', action: 'wait' }) });
  if (actions.reassign) menu.push({ key: 'reassign', label: t('action.reassign'), onSelect: () => setDialog({ kind: 'reassign' }) });
  if (actions.remind)
    menu.push({
      key: 'remind',
      label: blockedHours !== null ? t('action.remind_blocked') : t('action.remind'),
      disabled: blockedHours !== null,
      onSelect: () => void run('remind', 'remind.sent'),
    });
  if (actions.edit) menu.push({ key: 'edit', label: t('action.edit'), onSelect: () => setDialog({ kind: 'edit' }) });
  if (actions.reopen) menu.push({ key: 'reopen', label: t('action.reopen'), onSelect: () => setDialog({ kind: 'reason', action: 'reopen' }) });
  if (actions.stop_repeat && task.series_id)
    menu.push({ key: 'stop', label: t('action.stop_repeat'), onSelect: () => setDialog({ kind: 'stop-repeat' }) });
  if (actions.close_unproven)
    menu.push({ key: 'unproven', label: t('action.close_unproven'), danger: true, onSelect: () => setDialog({ kind: 'reason', action: 'close-unproven' }) });
  if (actions.cancel)
    menu.push({ key: 'cancel', label: t('action.cancel'), danger: true, onSelect: () => setDialog({ kind: 'reason', action: 'cancel' }) });

  const known = knownFailureKey(failure);
  const facts = record?.access ? record.facts : [];

  return (
    <article className="flex flex-col gap-5" aria-labelledby={`task-${task.id}-title`}>
      <header className="flex flex-col gap-2">
        <H id={`task-${task.id}-title`} className={headingLevel === 1 ? 'text-2xl font-semibold' : 'pe-10 text-lg font-semibold'}>
          {title(task)}
        </H>
        <p className="text-sm text-muted-foreground">
          <Ltr>{task.number}</Ltr>
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <StateBadge state={task.state} />
          {task.closed_as ? <ClosureChip closedAs={task.closed_as} /> : null}
          <TaskFlags task={task} />
          <PriorityText priority={task.priority} />
        </div>
        {task.state === 'WAITING' && task.waiting_reason ? (
          <p className="text-sm">{t('detail.waiting_for', { reason: task.waiting_reason })}</p>
        ) : null}
        {task.close_reason ? <p className="text-sm">{t('detail.close_reason', { reason: task.close_reason })}</p> : null}
      </header>

      <div role="status" aria-live="polite">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>
      {failure && known ? (
        <InlineMessage tone="danger" role="alert">
          {t(known)}
          {known === 'err.NEEDS_PROOF' && href ? (
            <>
              {' '}
              <Link href={href} className="font-medium underline">
                {t('action.open_record', { record: recordLabel })}
              </Link>
            </>
          ) : null}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}

      {primary || menu.length ? (
        <div className="sticky bottom-0 z-10 -mx-1 flex flex-wrap items-center gap-2 bg-card px-1 py-2 md:static md:bg-transparent md:p-0">
          {primary}
          {menu.length ? (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button type="button" variant="outline" disabled={busy}>
                  {primary ? t('action.more') : t('action.menu')}
                  <ChevronDownIcon aria-hidden="true" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {menu.map((item, index) => (
                  <span key={item.key}>
                    {item.danger && index > 0 && !menu[index - 1]!.danger ? <DropdownMenuSeparator /> : null}
                    <DropdownMenuItem
                      disabled={item.disabled}
                      className={item.danger ? 'text-danger-fg' : undefined}
                      onSelect={item.onSelect}
                    >
                      {item.label}
                    </DropdownMenuItem>
                  </span>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          ) : null}
          <Button
            type="button"
            variant="ghost"
            onClick={() => void copyLink(taskHref(task.id)).then((ok) => setNotice(ok ? t('notice.link_copied') : t('notice.link_failed')))}
          >
            {t('action.copy_link')}
          </Button>
        </div>
      ) : null}
      {actions.remind && blockedHours !== null ? <p className="text-xs text-muted-foreground">{t('remind.blocked')}</p> : null}

      {toldOnly ? <ResultOnly task={task} /> : <EarlierSteps task={task} />}
      <ResultSection task={task} />

      {toldOnly ? null : (
        <>
          <section aria-labelledby={`task-${task.id}-proof`} className="rounded-card border border-info-border bg-info-bg p-4 text-info-fg">
            <h3 id={`task-${task.id}-proof`} className="mb-1 text-base font-semibold">
              {t('proof.title')}
            </h3>
            {kind === 'record' ? (
              <>
                <p className="text-sm">
                  {t('proof.record', {
                    record: recordLabel ?? t('record.generic'),
                    state: task.proof_state ? proofStateText(task.proof_state) : t('proof.target_unknown'),
                  })}
                </p>
                {open ? <p className="mt-1 text-sm">{t('proof.record_why')}</p> : null}
              </>
            ) : kind === 'checklist' ? (
              <p className="text-sm">{t('proof.checklist')}</p>
            ) : (
              <p className="text-sm">{t('proof.manual')}</p>
            )}
            <AsksFor task={task} />
          </section>

          {task.record ? (
            <section aria-labelledby={`task-${task.id}-record`} className="flex flex-col gap-2 rounded-card border border-border p-4">
              <h3 id={`task-${task.id}-record`} className="text-base font-semibold">
                {t('record.title')}
              </h3>
              {record && !record.access && record.brief ? (
                <>
                  <p className="text-sm font-medium">{pick(record.brief.title_ar, record.brief.title_en)}</p>
                  {record.brief.lines.length > 0 ? (
                    <dl className="grid grid-cols-1 gap-x-4 gap-y-1 text-sm sm:grid-cols-2">
                      {record.brief.lines.map((line, index) => (
                        <div key={index} className="flex min-w-0 flex-col">
                          <dt className="text-xs text-muted-foreground">{pick(line.label_ar, line.label_en)}</dt>
                          <dd className="wrap-anywhere whitespace-pre-line">{pick(line.value_ar, line.value_en)}</dd>
                        </div>
                      ))}
                    </dl>
                  ) : null}
                  <p className="text-xs text-muted-foreground">{t('record.brief_note')}</p>
                </>
              ) : record && !record.access ? (
                <p className="flex items-center gap-2 text-sm text-muted-foreground">
                  <LockIcon className="size-4" aria-hidden="true" />
                  {t('record.no_access')}
                </p>
              ) : (
                <>
                  <p className="text-sm font-medium">
                    {recordLabel}
                    {record?.state ? <span className="text-muted-foreground"> · {proofStateText(record.state)}</span> : null}
                  </p>
                  {facts.length ? (
                    <dl className="grid grid-cols-1 gap-x-4 gap-y-1 text-sm sm:grid-cols-2">
                      {facts.slice(0, 3).map((fact) => (
                        <div key={fact.code} className="flex flex-col">
                          <dt className="text-xs text-muted-foreground">{factLabel(fact.code)}</dt>
                          <dd>{factValue(fact)}</dd>
                        </div>
                      ))}
                    </dl>
                  ) : null}
                  {href ? (
                    <Link href={href} className="text-sm font-medium text-primary underline-offset-4 hover:underline">
                      {t('action.open_record', { record: recordLabel })}
                    </Link>
                  ) : null}
                </>
              )}
            </section>
          ) : null}

          <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
            <section aria-labelledby={`task-${task.id}-details`} className="flex flex-col gap-2">
              <h3 id={`task-${task.id}-details`} className="text-base font-semibold">
                {t('detail.details')}
              </h3>
              <dl className="flex flex-col gap-2 text-sm">
                <Row label={t('detail.source')}>{t(`source.${task.source}`)}</Row>
                <Row label={t('detail.due')}>
                  {task.due_on ? dates.civil(task.due_on) : t('detail.no_due')}
                  {task.due_at ? <span className="text-muted-foreground"> · {dates.instant(task.due_at)}</span> : null}
                </Row>
                <Row label={t('detail.priority')}>{t(`priority.${task.priority}`)}</Row>
                <Row label={t('detail.repeat')}>{task.series_id ? seriesText(task.series) : t('repeat.NONE')}</Row>
                {task.details ? (
                  <Row label={t('detail.description')}>
                    <span className="whitespace-pre-line break-words">{task.details}</span>
                  </Row>
                ) : null}
              </dl>
            </section>
            <section aria-labelledby={`task-${task.id}-people`} className="flex flex-col gap-2">
              <h3 id={`task-${task.id}-people`} className="text-base font-semibold">
                {t('people.title')}
              </h3>
              <dl className="flex flex-col gap-2 text-sm">
                <Row label={t('people.subject')}>
                  {task.subject ? (
                    <Link href={`/people/employees/${task.subject.id}`} className="text-primary underline-offset-4 hover:underline">
                      {employeeText(task.subject)}
                    </Link>
                  ) : (
                    t('people.none')
                  )}
                </Row>
                <Row label={t('people.requester')}>{task.requester ? memberText(task.requester) : t('people.none')}</Row>
                <Row label={t('people.creator')}>
                  {task.creator
                    ? memberText(task.creator)
                    : task.rule
                      ? ruleLabel(task.rule, task.source)
                      : t('creator.system')}
                </Row>
                <Row label={t('people.assignee')}>{assigneeText(task)}</Row>
              </dl>
            </section>
          </div>

          <TaskChecklist task={task} canEdit={isPartyToTask} onChanged={(next) => changed(next, 'notice.saved')} />
          <TaskComments taskId={task.id} canComment={actions.comment} candidates={directory.mentionCandidates} />
          <TaskTimeline taskId={task.id} source={task.source} refreshKey={timelineKey} />
        </>
      )}

      {dialog?.kind === 'reason' ? (
        <ReasonDialog
          task={task}
          action={dialog.action}
          onClose={() => setDialog(null)}
          onStale={onReload}
          onDone={(next) => changed(next, `notice.${dialog.action === 'close-unproven' ? 'closed_unproven' : dialog.action}`)}
        />
      ) : null}
      {dialog?.kind === 'reassign' ? (
        <ReassignDialog task={task} onClose={() => setDialog(null)} onStale={onReload} onDone={(next) => changed(next, 'notice.reassigned')} />
      ) : null}
      {dialog?.kind === 'edit' ? (
        <EditTaskDialog task={task} onClose={() => setDialog(null)} onStale={onReload} onDone={(next) => changed(next, 'notice.saved')} />
      ) : null}
      {dialog?.kind === 'answer' ? (
        <AnswerDialog
          task={task}
          onClose={(stale) => {
            setDialog(null);
            if (stale) onReload();
          }}
          onDone={(next) => changed(next, 'notice.done')}
        />
      ) : null}
      {dialog?.kind === 'confirm-done' ? (
        <ConfirmDialog
          title={t('dlg.done.title')}
          text={t('done.unticked')}
          confirmLabel={t('action.done')}
          busy={busy}
          onConfirm={() => void run('done', 'notice.done')}
          onClose={() => setDialog(null)}
        />
      ) : null}
      {dialog?.kind === 'stop-repeat' ? (
        <ConfirmDialog
          title={t('dlg.stop_repeat.title')}
          text={t('dlg.stop_repeat.text')}
          confirmLabel={t('action.stop_repeat')}
          busy={busy}
          failure={failure}
          onConfirm={() => void stopRepeat()}
          onClose={() => setDialog(null)}
        />
      ) : null}
    </article>
  );

  function proofStateText(code: string): string {
    const key = `proof_state.${code}`;
    return t(key, { defaultValue: code });
  }

  function factLabel(code: string): string {
    return t(`fact.${code}`, { defaultValue: t('fact.other') });
  }

  function factValue(fact: TaskRecordFact): string {
    if (typeof fact.money === 'number') return t('fact.money', { amount: formatAmount(fact.money, pick('ar', 'en')) });
    if (fact.date) return dates.civil(fact.date);
    return fact.text ?? '';
  }
}

/** In place of the work itself, for somebody who is only told the result. */
function ResultOnly({ task }: { task: Task }) {
  const { t } = useTasksTranslation();
  return <p className="text-sm text-muted-foreground">{t(isOpenState(task.state) ? 'answers.told_open' : 'answers.told')}</p>;
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5 sm:flex-row sm:gap-3">
      <dt className="text-muted-foreground sm:w-32 sm:shrink-0">{label}</dt>
      <dd className="min-w-0">{children}</dd>
    </div>
  );
}
