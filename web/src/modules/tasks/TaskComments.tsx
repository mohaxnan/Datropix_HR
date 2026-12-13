import { AtSignIcon } from 'lucide-react';
import { type KeyboardEvent, useRef, useState } from 'react';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { LoadMore } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { ConfirmDialog, TextArea, knownFailureKey } from './TaskDialogs';
import { tasksApi } from './tasksApi';
import {
  COMMENT_MAX,
  type MentionCandidate,
  commentError,
  filterCandidates,
  mayEditComment,
  mentionQuery,
  mentionsInText,
} from './tasksModel';
import type { TaskComment } from './tasksTypes';
import { useMemberText } from './tasksUi';
import { useTasksTranslation } from './useTasksTranslation';

/**
 * «التعليقات» (spec 11 §3.1): oldest first, «@» suggests people (TASK_MENTION is sent by the server, never
 * the text), own comment editable for 15 minutes («(معدّل)»), deletable («حُذف التعليق» stays).
 * Comment text is never logged or sent anywhere else by the web app.
 */
export function TaskComments({
  taskId,
  canComment,
  candidates,
}: {
  taskId: string;
  canComment: boolean;
  candidates: readonly MentionCandidate[];
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const member = useMemberText();
  const list = usePaged((cursor) => tasksApi.comments(client, taskId, cursor), [client, taskId]);
  const headingId = `task-${taskId}-comments`;
  const [editing, setEditing] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<TaskComment | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function remove(comment: TaskComment) {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(async () => {
      const result = await tasksApi.deleteComment(client, taskId, comment.id);
      return { ...result, data: result.response.ok ? true : undefined };
    });
    setBusy(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    setDeleting(null);
    list.update((items) => items.map((c) => (c.id === comment.id ? { ...c, body: null, deleted: true } : c)));
  }

  const count = list.items.filter((c) => !c.deleted).length;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3">
      <h3 id={headingId} className="text-base font-semibold">
        {list.state.status === 'ready' ? t('comments.title_count', { n: count }) : t('comments.title')}
      </h3>
      {list.state.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} headingLevel={3} />
      ) : (
        <>
          {list.items.length === 0 ? <p className="text-sm text-muted-foreground">{t('comments.empty')}</p> : null}
          <ol className="flex flex-col gap-3">
            {list.items.map((comment) => (
              <li key={comment.id} className="flex flex-col gap-1 rounded-card border border-border bg-muted/40 p-3">
                <p className="text-xs text-muted-foreground">
                  <span className="font-medium text-foreground">{member(comment.author)}</span>
                  {' · '}
                  {dates.instant(comment.created_at)}
                  {comment.edited_at && !comment.deleted ? ` ${t('comments.edited')}` : null}
                </p>
                {comment.deleted ? (
                  <p className="text-sm italic text-muted-foreground">{t('comments.deleted')}</p>
                ) : editing === comment.id ? (
                  <CommentEditor
                    taskId={taskId}
                    comment={comment}
                    onCancel={() => setEditing(null)}
                    onSaved={(saved) => {
                      setEditing(null);
                      list.update((items) => items.map((c) => (c.id === saved.id ? saved : c)));
                    }}
                  />
                ) : (
                  <p className="whitespace-pre-line break-words text-sm">{comment.body}</p>
                )}
                {comment.own && !comment.deleted && editing !== comment.id ? (
                  <div className="flex flex-wrap gap-2">
                    {mayEditComment(comment.created_at) ? (
                      <Button type="button" variant="ghost" size="sm" onClick={() => setEditing(comment.id)}>
                        {t('comments.edit')}
                      </Button>
                    ) : null}
                    <Button type="button" variant="ghost" size="sm" onClick={() => setDeleting(comment)}>
                      {t('comments.delete')}
                    </Button>
                  </div>
                ) : null}
              </li>
            ))}
          </ol>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
          {canComment ? (
            <CommentComposer
              taskId={taskId}
              candidates={candidates}
              onAdded={(comment) => list.update((items) => [...items.filter((c) => c.id !== comment.id), comment])}
            />
          ) : null}
        </>
      )}
      {deleting ? (
        <ConfirmDialog
          title={t('comments.delete_title')}
          text={t('comments.delete_text')}
          confirmLabel={t('comments.delete')}
          destructive
          busy={busy}
          failure={failure}
          onConfirm={() => void remove(deleting)}
          onClose={() => {
            setDeleting(null);
            setFailure(null);
          }}
        />
      ) : null}
    </section>
  );
}

function CommentComposer({
  taskId,
  candidates,
  onAdded,
}: {
  taskId: string;
  candidates: readonly MentionCandidate[];
  onAdded: (comment: TaskComment) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const [text, setText] = useState('');
  const [chosen, setChosen] = useState<MentionCandidate[]>([]);
  const [query, setQuery] = useState<{ start: number; query: string } | null>(null);
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [sent, setSent] = useState(false);
  const areaRef = useRef<HTMLTextAreaElement>(null);
  const suggestions = query && candidates.length ? filterCandidates(candidates, query.query) : [];
  const listId = `task-${taskId}-mentions`;

  function onChange(value: string, caret: number) {
    setText(value);
    setSent(false);
    setQuery(mentionQuery(value, caret));
  }

  function choose(candidate: MentionCandidate) {
    if (!query) return;
    const before = text.slice(0, query.start);
    const after = text.slice(query.start + 1 + query.query.length);
    const next = `${before}@${candidate.label} ${after}`;
    setText(next);
    setChosen((list) => [...list.filter((c) => c.membershipId !== candidate.membershipId), candidate]);
    setQuery(null);
    requestAnimationFrame(() => {
      const area = areaRef.current;
      if (!area) return;
      area.focus();
      const caret = before.length + candidate.label.length + 2;
      area.setSelectionRange(caret, caret);
    });
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === 'Escape' && query) {
      event.stopPropagation();
      setQuery(null);
    }
  }

  async function send() {
    const problem = commentError(text);
    setError(problem);
    if (problem) return;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => tasksApi.addComment(client, taskId, text.trim(), mentionsInText(text, chosen)));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    setText('');
    setChosen([]);
    setSent(true);
    onAdded(outcome.data);
  }

  return (
    <div className="flex flex-col gap-2">
      <div role="status" aria-live="polite" className="sr-only">
        {sent ? t('comments.sent') : ''}
      </div>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <Field
        label={t('comments.new')}
        hint={candidates.length ? t('comments.hint', { max: COMMENT_MAX }) : t('comments.hint_plain', { max: COMMENT_MAX })}
        error={error ? t(`form.err.${error}`, { max: COMMENT_MAX }) : undefined}
      >
        {(control) => (
          <TextArea
            {...control}
            ref={areaRef}
            name="comment"
            placeholder={t('comments.placeholder')}
            value={text}
            aria-controls={suggestions.length ? listId : undefined}
            onKeyDown={onKeyDown}
            onChange={(e) => onChange(e.target.value, e.target.selectionStart ?? e.target.value.length)}
          />
        )}
      </Field>
      {suggestions.length ? (
        <ul id={listId} aria-label={t('comments.mention_list')} className="flex flex-col gap-1 rounded-card border border-border bg-card p-1">
          {suggestions.map((candidate) => (
            <li key={candidate.membershipId}>
              <Button type="button" variant="ghost" size="sm" className="w-full justify-start" onClick={() => choose(candidate)}>
                <AtSignIcon aria-hidden="true" />
                {t('comments.mention', { name: candidate.label })}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      <div>
        <Button type="button" disabled={saving} onClick={() => void send()}>
          {saving ? t('common.saving') : t('comments.send')}
        </Button>
      </div>
    </div>
  );
}

function CommentEditor({
  taskId,
  comment,
  onCancel,
  onSaved,
}: {
  taskId: string;
  comment: TaskComment;
  onCancel: () => void;
  onSaved: (comment: TaskComment) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const [text, setText] = useState(comment.body ?? '');
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function save() {
    const problem = commentError(text);
    setError(problem);
    if (problem) return;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => tasksApi.editComment(client, taskId, comment.id, text.trim()));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    onSaved(outcome.data);
  }

  const known = knownFailureKey(failure);
  return (
    <div className="flex flex-col gap-2">
      {failure ? (
        known ? (
          <InlineMessage tone="danger" role="alert">
            {t(known)}
          </InlineMessage>
        ) : (
          <SaveFailureMessage failure={failure} />
        )
      ) : null}
      <Field label={t('comments.edit_label')} error={error ? t(`form.err.${error}`, { max: COMMENT_MAX }) : undefined}>
        {(control) => <TextArea {...control} name="comment-edit" value={text} onChange={(e) => setText(e.target.value)} />}
      </Field>
      <div className="flex gap-2">
        <Button type="button" size="sm" disabled={saving} onClick={() => void save()}>
          {saving ? t('common.saving') : t('comments.save')}
        </Button>
        <Button type="button" variant="ghost" size="sm" disabled={saving} onClick={onCancel}>
          {t('common.cancel')}
        </Button>
      </div>
    </div>
  );
}
