import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { AnswersList } from '@/modules/approvals/designer/AnswersSection';
import { RequestFormFields } from '@/modules/approvals/designer/RequestFormFields';
import { type AnswerErrors, serverAnswerErrors, toAnswers, valuesFromAnswers } from '@/modules/approvals/designer/formModel';
import { STALE_KEY, TaskFormDialog, knownFailureKey } from './TaskDialogs';
import { tasksApi } from './tasksApi';
import { isOpenState } from './tasksModel';
import type { Task, TaskMember } from './tasksTypes';
import { Ltr, useMemberText, useTaskTitle } from './tasksUi';
import { useTasksTranslation } from './useTasksTranslation';

/**
 * Closing a task that asks for a result (T-0199): its fields as a form. A refused answer is shown at its
 * field. When somebody changed the task meanwhile, the new state is read and the typed answers stay.
 */
export function AnswerDialog({
  task: given,
  onClose,
  onDone,
}: {
  task: Task;
  /** `stale` = the task is no longer as the caller holds it. */
  onClose: (stale: boolean) => void;
  onDone: (task: Task) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const title = useTaskTitle();
  const [task, setTask] = useState(given);
  const fields = task.result_fields ?? [];
  const [values, setValues] = useState(() => valuesFromAnswers(fields, given.result));
  const [errors, setErrors] = useState<AnswerErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const stale = task !== given;

  async function submit(): Promise<boolean> {
    const checked = toAnswers(fields, values, today);
    setErrors(checked.errors);
    setFailure(null);
    if (Object.keys(checked.errors).length) return true;
    setSaving(true);
    const outcome = await callApi(() => tasksApi.close(client, task.id, { version: task.version, result: checked.answers }));
    if (outcome.ok) {
      setSaving(false);
      onDone(outcome.data);
      return false;
    }
    if (knownFailureKey(outcome.failure) === STALE_KEY) {
      const fresh = await callApi(() => tasksApi.get(client, task.id));
      if (fresh.ok) setTask(fresh.data);
    }
    setSaving(false);
    const refused = serverAnswerErrors(outcome.failure.details, 'result');
    if (Object.keys(refused).length) {
      setErrors(refused);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  if (!task.actions.done) return <CannotClose task={task} onClose={() => onClose(stale)} />;
  return (
    <TaskFormDialog
      title={t('dlg.done.title')}
      description={title(task)}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(stale)}
      onSubmit={submit}
      submitLabel={t('action.done')}
      stickyActions
    >
      {task.result ? <InlineMessage tone="info">{t('answers.prefilled')}</InlineMessage> : null}
      <EarlierSteps task={task} inDialog />
      <RequestFormFields
        fields={fields}
        values={values}
        errors={errors}
        today={today}
        idPrefix="result"
        onChange={(key, value) => {
          setValues((now) => ({ ...now, [key]: value }));
          setErrors((now) => Object.fromEntries(Object.entries(now).filter(([name]) => name !== key)));
        }}
      />
    </TaskFormDialog>
  );
}

/** The same form from the board: a card does not carry the fields, so the task is read first. */
export function AnswerCardDialog({ taskId, onClose, onDone }: { taskId: string; onClose: (stale: boolean) => void; onDone: (task: Task) => void }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const load = useApiLoad(() => tasksApi.get(client, taskId), [client, taskId]);
  if (load.state.status === 'ready') return <AnswerDialog task={load.state.data} onClose={onClose} onDone={onDone} />;
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose(false) : undefined)}>
      <DialogContent closeLabel={t('common.close')} aria-describedby={undefined}>
        <DialogTitle>{t('dlg.done.title')}</DialogTitle>
        {load.state.status === 'failed' ? (
          <ApiFailureState failure={load.state.failure} onRetry={load.reload} headingLevel={3} />
        ) : (
          <LoadingState lines={3} label={t('page.loading_task')} />
        )}
      </DialogContent>
    </Dialog>
  );
}

function CannotClose({ task, onClose }: { task: Task; onClose: () => void }) {
  const { t } = useTasksTranslation();
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{t('dlg.done.title')}</DialogTitle>
        <DialogDescription>{t(!isOpenState(task.state) ? 'answers.closed_meanwhile' : task.in_pool ? 'answers.take_first' : 'answers.not_yours')}</DialogDescription>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            {t('common.close')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** What closing the task will ask for, in one sentence (nothing when it asks for nothing). */
export function AsksFor({ task }: { task: Task }) {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const fields = task.result_fields ?? [];
  if (!fields.length || !isOpenState(task.state)) return null;
  return (
    <>
      <p className="mt-1 text-sm">{t('answers.asks')}</p>
      <ul className="list-disc ps-5 text-sm">
        {fields.map((field) => (
          <li key={field.key}>{pick(field.label_ar, field.label_en)}</li>
        ))}
      </ul>
      {task.checklist_done < task.checklist_total ? <p className="mt-1 text-sm">{t('answers.items_first')}</p> : null}
    </>
  );
}

/** The answers this task gave back; on an open task, those from before it was opened again. */
export function ResultSection({ task }: { task: Task }) {
  const { t } = useTasksTranslation();
  const fields = task.result_fields ?? [];
  if (!task.result || !fields.length) return null;
  const done = task.state === 'DONE';
  return (
    <section aria-labelledby={`task-${task.id}-result`} className="flex flex-col gap-3 rounded-card border border-border p-4">
      <div>
        <h3 id={`task-${task.id}-result`} className="text-base font-semibold">
          {t(done ? 'answers.result' : 'answers.before_reopen')}
        </h3>
        {done && task.closed_by && task.closed_at ? (
          <AnsweredBy person={task.closed_by} at={task.closed_at} />
        ) : null}
      </div>
      <Answers fields={fields} result={task.result} />
    </section>
  );
}

/** What the earlier steps of the same plan gave back, oldest first: read before doing this one. */
export function EarlierSteps({ task, inDialog = false }: { task: Task; inDialog?: boolean }) {
  const { t } = useTasksTranslation();
  const steps = task.previous_results ?? [];
  if (!steps.length) return null;
  const id = `task-${task.id}-earlier${inDialog ? '-dialog' : ''}`;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3 rounded-card border border-border bg-muted/40 p-4">
      <h3 id={id} className="text-base font-semibold">
        {t('answers.earlier')}
      </h3>
      <ol className="flex flex-col gap-4">
        {steps.map((step) => (
          <li key={step.task_id} className="flex flex-col gap-2">
            <div>
              <p className="text-sm font-medium">
                {step.title} <span className="font-normal text-muted-foreground"><Ltr>{step.number}</Ltr></span>
              </p>
              {step.closed_by && step.closed_at ? (
                <AnsweredBy person={step.closed_by} at={step.closed_at} />
              ) : null}
            </div>
            <Answers fields={step.result_fields} result={step.result} />
          </li>
        ))}
      </ol>
    </section>
  );
}

/** Who answered and when. Each in its own `bdi`: an employee code beside a date would change places in Arabic. */
function AnsweredBy({ person, at }: { person: TaskMember; at: string }) {
  const { t } = useTasksTranslation();
  const dates = useDateFormatters();
  const member = useMemberText();
  return (
    <p className="text-xs text-muted-foreground">
      <bdi>{t('answers.by', { person: member(person) })}</bdi> · <bdi>{dates.instant(at)}</bdi>
    </p>
  );
}

function Answers({ fields, result }: { fields: NonNullable<Task['result_fields']>; result: Record<string, unknown> }) {
  const { t } = useTasksTranslation();
  if (!fields.some((field) => field.key && field.key in result)) return <p className="text-sm text-muted-foreground">{t('answers.none')}</p>;
  return <AnswersList fields={fields} answers={result} />;
}
