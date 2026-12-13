import { ArrowDownIcon, ArrowUpIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { moveItem } from '@/modules/approvals/approvalsForms';
import { ConfirmDialog, knownFailureKey } from './TaskDialogs';
import { tasksApi } from './tasksApi';
import { CHECKLIST_MAX_ITEMS, CHECKLIST_TEXT_MAX, isOpenState } from './tasksModel';
import type { Task } from './tasksTypes';
import { useMemberText } from './tasksUi';
import { useTasksTranslation } from './useTasksTranslation';

type Draft = { id: string | null; text: string };

/**
 * «قائمة التحقق» (spec 11 §3.1): tick / untick (who and when shown), and — for the creator or the
 * assignee while the task is open — add, edit, reorder, remove. In CHECKLIST proof mode the last tick
 * closes the task, so it asks first (`checklist.last`).
 */
export function TaskChecklist({
  task,
  canEdit,
  onChanged,
}: {
  task: Task;
  canEdit: boolean;
  onChanged: (task: Task) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const member = useMemberText();
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [confirmLast, setConfirmLast] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Draft[] | null>(null);
  const [draftErrors, setDraftErrors] = useState<Array<string | undefined>>([]);
  const open = isOpenState(task.state);
  const items = [...task.checklist].sort((a, b) => a.position - b.position);
  const headingId = `task-${task.id}-checklist`;

  async function tick(itemId: string, done: boolean) {
    setBusy(itemId);
    setFailure(null);
    const outcome = await callApi(() => tasksApi.tick(client, task.id, itemId, done));
    setBusy(null);
    setConfirmLast(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    onChanged(outcome.data);
  }

  function onToggle(itemId: string, done: boolean) {
    const remaining = items.filter((item) => !item.done).length;
    if (done && remaining === 1 && task.proof_mode === 'CHECKLIST') {
      setConfirmLast(itemId);
      return;
    }
    void tick(itemId, done);
  }

  async function saveDrafts() {
    if (!drafts) return;
    const errors = drafts.map((d) => (!d.text.trim() ? 'required' : d.text.trim().length > CHECKLIST_TEXT_MAX ? 'item_long' : undefined));
    setDraftErrors(errors);
    if (errors.some(Boolean)) return;
    setBusy('save');
    setFailure(null);
    const outcome = await callApi(() =>
      tasksApi.replaceChecklist(client, task.id, drafts.map((d) => ({ id: d.id, text: d.text.trim() }))),
    );
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    setDrafts(null);
    onChanged(outcome.data);
  }

  const known = knownFailureKey(failure);
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 id={headingId} className="text-base font-semibold">
          {t('checklist.title', { done: task.checklist_done, total: task.checklist_total })}
        </h3>
        {canEdit && open && !drafts ? (
          <Button type="button" variant="ghost" size="sm" onClick={() => setDrafts(items.map((i) => ({ id: i.id, text: i.text })))}>
            <PencilIcon aria-hidden="true" />
            {t('checklist.edit')}
          </Button>
        ) : null}
      </div>
      {failure ? (
        known ? (
          <InlineMessage tone="danger" role="alert">
            {t(known)}
          </InlineMessage>
        ) : (
          <SaveFailureMessage failure={failure} />
        )
      ) : null}

      {drafts ? (
        <div className="flex flex-col gap-2">
          <ol className="flex flex-col gap-2">
            {drafts.map((draft, index) => (
              <li key={draft.id ?? `new-${index}`} className="flex items-start gap-2">
                <Field
                  className="flex-1"
                  label={<span className="sr-only">{t('new.checklist_item', { n: index + 1 })}</span>}
                  error={draftErrors[index] ? t(`form.err.${draftErrors[index]}`, { max: CHECKLIST_TEXT_MAX }) : undefined}
                >
                  {(control) => (
                    <Input
                      {...control}
                      value={draft.text}
                      onChange={(e) => setDrafts(drafts.map((d, i) => (i === index ? { ...d, text: e.target.value } : d)))}
                    />
                  )}
                </Field>
                <Button type="button" variant="ghost" size="icon" aria-label={t('new.item_up', { n: index + 1 })} disabled={index === 0} onClick={() => setDrafts(moveItem(drafts, index, -1))}>
                  <ArrowUpIcon aria-hidden="true" />
                </Button>
                <Button type="button" variant="ghost" size="icon" aria-label={t('new.item_down', { n: index + 1 })} disabled={index === drafts.length - 1} onClick={() => setDrafts(moveItem(drafts, index, 1))}>
                  <ArrowDownIcon aria-hidden="true" />
                </Button>
                <Button type="button" variant="ghost" size="icon" aria-label={t('new.item_remove', { n: index + 1 })} onClick={() => setDrafts(drafts.filter((_, i) => i !== index))}>
                  <Trash2Icon aria-hidden="true" />
                </Button>
              </li>
            ))}
          </ol>
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="outline" size="sm" disabled={drafts.length >= CHECKLIST_MAX_ITEMS} onClick={() => setDrafts([...drafts, { id: null, text: '' }])}>
              <PlusIcon aria-hidden="true" />
              {t('new.add_item')}
            </Button>
            <Button type="button" size="sm" disabled={busy === 'save'} onClick={() => void saveDrafts()}>
              {busy === 'save' ? t('common.saving') : t('checklist.save')}
            </Button>
            <Button type="button" variant="ghost" size="sm" disabled={busy === 'save'} onClick={() => setDrafts(null)}>
              {t('common.cancel')}
            </Button>
          </div>
        </div>
      ) : items.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('checklist.empty')}</p>
      ) : (
        <ul className="flex flex-col gap-2">
          {items.map((item) => (
            <li key={item.id} className="flex flex-col gap-0.5">
              <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  className="size-4 accent-primary"
                  checked={item.done}
                  disabled={!canEdit || !open || busy !== null}
                  onChange={(e) => onToggle(item.id, e.target.checked)}
                />
                <span className={item.done ? 'text-muted-foreground line-through' : undefined}>{item.text}</span>
              </label>
              {item.done && item.done_at ? (
                <p className="ps-6 text-xs text-muted-foreground">
                  {t('checklist.ticked_by', { who: member(item.done_by), at: dates.instant(item.done_at) })}
                </p>
              ) : null}
            </li>
          ))}
        </ul>
      )}
      {confirmLast ? (
        <ConfirmDialog
          title={t('checklist.last_title')}
          text={t('checklist.last')}
          confirmLabel={t('checklist.last_confirm')}
          busy={busy === confirmLast}
          onConfirm={() => void tick(confirmLast, true)}
          onClose={() => setConfirmLast(null)}
        />
      ) : null}
    </section>
  );
}
