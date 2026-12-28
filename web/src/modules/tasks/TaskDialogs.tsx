import { type ChangeEvent, type ComponentProps, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { MemberField } from '@/modules/approvals/pickers';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { type SimpleAction, tasksApi } from './tasksApi';
import {
  REASON_LIMITS,
  REASSIGN_REASON_MAX,
  type ReasonAction,
  TITLE_MAX,
  TITLE_MIN,
  DETAILS_MAX,
  reasonError,
} from './tasksModel';
import { TASK_PRIORITIES, type Task, type TaskPriority } from './tasksTypes';
import { useTaskDirectory } from './useTaskDirectory';
import { useTasksTranslation } from './useTasksTranslation';

/** Contract error codes of the task actions that have their own sentence (spec 11 §3.2 "Errors"). */
const KNOWN_CODES = [
  'NEEDS_PROOF',
  'NEEDS_CHECKLIST',
  'STATE_CHANGED',
  'REMINDED_RECENTLY',
  'NOT_REOPENABLE',
  'EDIT_WINDOW_PASSED',
  'OUT_OF_REACH',
] as const;

/**
 * "Somebody acted first, or the version sent is old", as `knownFailureKey` names it. The server answers 409
 * `CONFLICT` and puts the reason in the details (`tasks::conflict`, field `task`), never in the top-level code.
 */
export const STALE_KEY = 'err.STATE_CHANGED';

/** The sentence for a known refusal (`err.*`), else null (the generic save-failure message is shown). */
export function knownFailureKey(failure: ApiFailure | null): string | null {
  if (!failure) return null;
  if ((KNOWN_CODES as readonly string[]).includes(failure.code)) return `err.${failure.code}`;
  const detail = failure.details.find((d) => (KNOWN_CODES as readonly string[]).includes(d.code));
  return detail ? `err.${detail.code}` : null;
}

/** FormDialog + the known-refusal sentence in place of the generic failure box. */
export function TaskFormDialog({
  failure,
  children,
  ...props
}: Omit<Parameters<typeof FormDialog>[0], 'failure'> & { failure: ApiFailure | null }) {
  const { t } = useTasksTranslation();
  const known = knownFailureKey(failure);
  return (
    <FormDialog {...props} failure={known ? null : failure}>
      {known ? (
        <InlineMessage tone="danger" role="alert">
          {t(known)}
        </InlineMessage>
      ) : null}
      {children}
    </FormDialog>
  );
}

function TextArea(props: ComponentProps<'textarea'>) {
  return (
    <textarea
      {...props}
      className="min-h-24 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
    />
  );
}
export { TextArea };

/**
 * One dialog for the actions that need a reason (spec 11 §3.2): «بانتظار…», «إلغاء المهمة»,
 * «إعادة فتح», «إغلاق دون إثبات» (with its warning text). The server checks again.
 */
export function ReasonDialog({
  task,
  action,
  onClose,
  onDone,
  onStale,
}: {
  task: Pick<Task, 'id' | 'version'>;
  action: ReasonAction;
  onClose: () => void;
  onDone: (task: Task) => void;
  /** The task changed meanwhile: the owner reloads it; the dialog stays open with what was typed. */
  onStale?: () => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const limits = REASON_LIMITS[action];
  const key = action === 'close-unproven' ? 'close_unproven' : action;

  async function submit(): Promise<boolean> {
    const problem = reasonError(action, reason);
    setError(problem);
    if (problem) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      tasksApi.action(client, task.id, action as SimpleAction, { reason: reason.trim(), version: task.version }),
    );
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      if (knownFailureKey(outcome.failure) === STALE_KEY) onStale?.();
      return false;
    }
    onDone(outcome.data);
    return false;
  }

  return (
    <TaskFormDialog
      title={t(`dlg.${key}.title`)}
      description={t(`dlg.${key}.text`)}
      saving={saving}
      failure={failure}
      hasErrors={!!error}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`dlg.${key}.submit`)}
      submitVariant={action === 'cancel' || action === 'close-unproven' ? 'destructive' : 'default'}
    >
      <Field
        label={t(`dlg.${key}.reason`)}
        hint={t('form.reason_hint', { min: limits.min, max: limits.max })}
        error={error ? t(`form.err.${error}`, { min: limits.min, max: limits.max }) : undefined}
        required
      >
        {(control) => <TextArea {...control} name="reason" value={reason} onChange={(e) => setReason(e.target.value)} />}
      </Field>
    </TaskFormDialog>
  );
}

/** «إعادة إسناد» (spec 11 §3.2, D5): a person or a role pool, reason 0–300. */
export function ReassignDialog({
  task,
  onClose,
  onDone,
  onStale,
}: {
  task: Pick<Task, 'id' | 'version' | 'pool_role'>;
  onClose: () => void;
  onDone: (task: Task) => void;
  onStale?: () => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const directory = useTaskDirectory();
  const [kind, setKind] = useState<'person' | 'role'>('person');
  const [person, setPerson] = useState('');
  const [role, setRole] = useState(task.pool_role?.id ?? '');
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<{ person?: string; role?: string; reason?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    const next: typeof errors = {};
    if (kind === 'person' && !person) next.person = 'required';
    if (kind === 'role' && !role) next.role = 'required';
    if (reason.trim().length > REASSIGN_REASON_MAX) next.reason = 'reason_long';
    setErrors(next);
    if (Object.keys(next).length) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      tasksApi.reassign(client, task.id, {
        assignee_membership_id: kind === 'person' ? person : null,
        pool_role_id: kind === 'role' ? role : null,
        reason: reason.trim() || null,
        version: task.version,
      }),
    );
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      if (knownFailureKey(outcome.failure) === STALE_KEY) onStale?.();
      return false;
    }
    onDone(outcome.data);
    return false;
  }

  return (
    <TaskFormDialog
      title={t('dlg.reassign.title')}
      description={t('dlg.reassign.text')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('dlg.reassign.submit')}
    >
      <AssigneeChoice
        kind={kind}
        onKind={setKind}
        person={person}
        onPerson={setPerson}
        role={role}
        onRole={setRole}
        personError={errors.person ? t(`form.err.${errors.person}`) : undefined}
        roleError={errors.role ? t(`form.err.${errors.role}`) : undefined}
        directory={directory}
      />
      <Field
        label={t('dlg.reassign.reason')}
        hint={t('form.reason_optional_hint', { max: REASSIGN_REASON_MAX })}
        error={errors.reason ? t(`form.err.${errors.reason}`, { max: REASSIGN_REASON_MAX }) : undefined}
      >
        {(control) => <TextArea {...control} name="reason" value={reason} onChange={(e) => setReason(e.target.value)} />}
      </Field>
    </TaskFormDialog>
  );
}

/** Person / role pool choice (new task, reassign, bulk reassign). */
export function AssigneeChoice({
  kind,
  onKind,
  person,
  onPerson,
  role,
  onRole,
  personError,
  roleError,
  directory,
}: {
  kind: 'person' | 'role';
  onKind: (kind: 'person' | 'role') => void;
  person: string;
  onPerson: (value: string) => void;
  role: string;
  onRole: (value: string) => void;
  personError?: string;
  roleError?: string;
  directory: ReturnType<typeof useTaskDirectory>;
}) {
  const { t } = useTasksTranslation();
  return (
    <fieldset className="flex flex-col gap-3">
      <legend className="mb-1 text-sm font-medium">
        {t('new.assignee')}
        <span aria-hidden="true" className="text-danger-fg">
          {' '}*
        </span>
      </legend>
      <div className="flex flex-wrap gap-4">
        {(['person', 'role'] as const).map((value) => (
          <label key={value} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="radio"
              name="assignee-kind"
              className="size-4 accent-primary"
              checked={kind === value}
              onChange={() => onKind(value)}
            />
            {t(`new.assignee_${value}`)}
          </label>
        ))}
      </div>
      {kind === 'person' ? (
        <MemberField
          label={t('new.assignee_person')}
          name="assignee"
          value={person}
          onChange={onPerson}
          members={directory.members}
          error={personError}
          hint={t('new.assignee_hint')}
          required
        />
      ) : (
        <Field label={t('new.assignee_role')} error={roleError} hint={t('new.role_hint')} required>
          {(control) =>
            directory.roles === null ? (
              <Input {...control} name="pool-role" dir="ltr" autoComplete="off" value={role} onChange={(e) => onRole(e.target.value)} />
            ) : (
              <Select
                {...control}
                name="pool-role"
                value={role}
                onChange={(e: ChangeEvent<HTMLSelectElement>) => onRole(e.target.value)}
                disabled={directory.roles === undefined}
              >
                <option value="">{t('new.pick_role')}</option>
                {(directory.roles ?? []).map((r) => (
                  <option key={r.id} value={r.id}>
                    {directory.roleName(r)}
                  </option>
                ))}
              </Select>
            )
          }
        </Field>
      )}
    </fieldset>
  );
}

/** «تعديل» (manual task, creator): title, details, due, priority — If-Match `version` (409 STATE_CHANGED). */
export function EditTaskDialog({
  task,
  onClose,
  onDone,
  onStale,
}: {
  task: Task;
  onClose: () => void;
  onDone: (task: Task) => void;
  onStale?: () => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const [title, setTitle] = useState(task.title);
  const [details, setDetails] = useState(task.details ?? '');
  const [dueOn, setDueOn] = useState(task.due_on ?? '');
  const [priority, setPriority] = useState<TaskPriority>(task.priority);
  const [errors, setErrors] = useState<{ title?: string; details?: string; due?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    const next: typeof errors = {};
    const clean = title.trim();
    if (clean.length < TITLE_MIN) next.title = clean ? 'title_short' : 'required';
    else if (clean.length > TITLE_MAX) next.title = 'title_long';
    if (details.length > DETAILS_MAX) next.details = 'details_long';
    // A due date already in the past may stay as it was; a NEW date may not be in the past.
    if (dueOn && dueOn !== task.due_on && dueOn < today) next.due = 'past';
    setErrors(next);
    if (Object.keys(next).length) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      tasksApi.update(client, task.id, {
        version: task.version,
        title: clean,
        details: details.trim() ? details : null,
        due_on: dueOn || null,
        due_at: dueOn && dueOn === task.due_on ? (task.due_at ?? null) : null,
        priority,
      }),
    );
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      if (knownFailureKey(outcome.failure) === STALE_KEY) onStale?.();
      return false;
    }
    onDone(outcome.data);
    return false;
  }

  return (
    <TaskFormDialog
      title={t('dlg.edit.title')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('new.title')} error={errors.title ? t(`form.err.${errors.title}`, { min: TITLE_MIN, max: TITLE_MAX }) : undefined} required>
        {(control) => <Input {...control} name="title" value={title} onChange={(e) => setTitle(e.target.value)} />}
      </Field>
      <Field label={t('new.details')} error={errors.details ? t(`form.err.${errors.details}`, { max: DETAILS_MAX }) : undefined}>
        {(control) => <TextArea {...control} name="details" value={details} onChange={(e) => setDetails(e.target.value)} />}
      </Field>
      <Field label={t('new.due')} hint={dueOn ? dates.civil(dueOn) : t('new.due_hint')} error={errors.due ? t(`form.err.${errors.due}`) : undefined}>
        {(control) => <Input {...control} type="date" name="due_on" value={dueOn} onChange={(e) => setDueOn(e.target.value)} />}
      </Field>
      <Field label={t('new.priority')}>
        {(control) => (
          <Select {...control} name="priority" value={priority} onChange={(e) => setPriority(e.target.value as TaskPriority)}>
            {TASK_PRIORITIES.map((p) => (
              <option key={p} value={p}>
                {t(`priority.${p}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
    </TaskFormDialog>
  );
}

/** A yes / no confirmation (done with unticked items, stop repeating, delete a comment). */
export function ConfirmDialog({
  title,
  text,
  confirmLabel,
  destructive = false,
  busy = false,
  failure = null,
  onConfirm,
  onClose,
}: {
  title: string;
  text: string;
  confirmLabel: string;
  destructive?: boolean;
  busy?: boolean;
  failure?: ApiFailure | null;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t } = useTasksTranslation();
  const known = knownFailureKey(failure);
  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>{text}</DialogDescription>
        {failure ? (
          <InlineMessage tone="danger" role="alert">
            {known ? t(known) : t('err.generic')}
          </InlineMessage>
        ) : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={busy}>
            {t('common.cancel')}
          </Button>
          <Button type="button" variant={destructive ? 'destructive' : 'default'} onClick={onConfirm} disabled={busy}>
            {busy ? t('common.working') : confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
