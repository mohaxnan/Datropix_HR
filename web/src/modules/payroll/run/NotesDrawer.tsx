import { NotebookPenIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { leaveApi } from '@/modules/leave/leaveApi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { isUnsure } from '../correctionModel';
import { callDelete, payrollApi } from '../payrollApi';
import type { PayrollRun, RunNote } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { DrawerPerson } from './AmountDrawer';
import { DrawerForm, PersonHead, SideDrawer, Steps } from './SideDrawer';

/** As long as the server takes them (contract `PayrollRunNoteInput`). */
const MAX_NOTE = 2_000;
/** The server counts characters, not the two halves some of them have. */
const lengthOf = (text: string) => [...text].length;

const has = ({ details }: ApiFailure, code: string) => details.some((one) => one.code === code);

interface Props {
  run: PayrollRun;
  person: DrawerPerson;
  before: string | null;
  after: string | null;
  onPerson: (id: string) => void;
  /** How many notes he has now. */
  onCount: (employeeId: string, count: number) => void;
  /** The run is no longer open: the page reads it again. */
  onStale: () => void;
  /** Opened from his drawer. */
  back?: boolean;
  onClose: () => void;
}

/** What the payroll team wrote about one person in this run (T-0280 S5). He never sees it, and it changes no amount. */
export function NotesDrawer({ person, before, after, onPerson, back, onClose, ...rest }: Props) {
  const { t } = usePayrollTranslation();
  return (
    <SideDrawer title={t('notes.title')} description={t('notes.about')} back={back} onClose={onClose}>
      <PersonHead {...person}>
        <Steps onPrevious={before === null ? null : () => onPerson(before)} onNext={after === null ? null : () => onPerson(after)} />
      </PersonHead>
      {/* What was read of one person never stands under the name of the next. */}
      <Notes key={person.id} person={person} {...rest} />
    </SideDrawer>
  );
}

function Notes({ run, person, onCount, onStale }: Pick<Props, 'run' | 'person' | 'onCount' | 'onStale'>) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const pick = usePick();
  const { state, reload } = useApiLoad(() => payrollApi.runNotes(client, run.id, person.id), [client, run.id, person.id, run.status]);
  const [writing, setWriting] = useState<RunNote | 'new' | null>(null);
  const [removing, setRemoving] = useState<RunNote | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const top = useRef<HTMLDivElement>(null);
  const read = state.status === 'ready' ? state.data : null;
  // While they are read again the last ones stay, and with them a form that somebody is writing in.
  const [kept, setKept] = useState(read);
  if (read && read !== kept) setKept(read);
  const shown = read ?? kept;
  useEffect(() => {
    if (read) onCount(person.id, read.items.length);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once for each answer
  }, [read]);

  if (!shown) {
    if (state.status !== 'failed') return <LoadingState lines={4} />;
    return has(state.failure, 'OWN_PAYSLIP') ? <InlineMessage tone="info">{t('notes.own')}</InlineMessage> : <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  }
  const { items, may_add: mayAdd } = shown;
  const reading = state.status === 'loading';
  /** The button that was pressed may be gone with its note. */
  const done = (message: string) => {
    setWriting(null);
    setRemoving(null);
    setSaid(message);
    reload();
    requestAnimationFrame(() => top.current?.focus());
  };
  const stale = (failure: ApiFailure) => {
    if (has(failure, 'RUN_NOT_OPEN')) onStale();
  };
  const nameOf = (who: RunNote['created_by']) => (who ? pick(who.full_name_ar ?? '', who.full_name_en ?? '') || who.employee_code : t('notes.someone'));
  return (
    <div ref={top} tabIndex={-1} className="flex flex-col gap-4 outline-none">
      <div role="status" className="empty:hidden">
        {said ? <InlineMessage tone="success">{said}</InlineMessage> : null}
      </div>
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {mayAdd ? (
        <Button type="button" variant="outline" className="w-fit max-md:h-11" aria-haspopup="dialog" disabled={reading} onClick={() => setWriting('new')}>
          <PlusIcon aria-hidden="true" />
          {t('notes.add')}
        </Button>
      ) : null}
      {items.length === 0 ? (
        <div className="flex flex-col items-center gap-2 rounded-card border border-border px-4 py-8 text-center text-sm text-muted-foreground">
          <NotebookPenIcon className="size-6" aria-hidden="true" />
          <p>{t(mayAdd ? 'notes.none' : 'notes.noneClosed')}</p>
        </div>
      ) : (
        <ul aria-label={t('notes.list')} className="flex flex-col gap-3">
          {items.map((note) => (
            <li key={note.id} data-note={note.id} className="flex flex-col gap-2 rounded-card border border-border px-3.5 py-3 text-sm">
              <p className="text-xs text-muted-foreground">
                <span className="font-semibold text-foreground">{nameOf(note.created_by)}</span> · {dates.instant(note.created_at)}
              </p>
              <p dir="auto" className="whitespace-pre-wrap wrap-anywhere">
                {note.text}
              </p>
              {note.updated_at ? <p className="text-xs text-muted-foreground">{t('notes.edited', { name: nameOf(note.updated_by), at: dates.instant(note.updated_at) })}</p> : null}
              {note.may_change ? (
                <div className="flex flex-wrap gap-2">
                  <Button type="button" variant="ghost" size="sm" className="max-md:h-11" aria-haspopup="dialog" disabled={reading} onClick={() => setWriting(note)}>
                    <PencilIcon aria-hidden="true" />
                    {t('notes.edit')} <span className="sr-only">({dates.instant(note.created_at)})</span>
                  </Button>
                  <Button type="button" variant="ghost" size="sm" className="text-danger-fg hover:text-danger-fg max-md:h-11" aria-haspopup="dialog" disabled={reading} onClick={() => setRemoving(note)}>
                    <Trash2Icon aria-hidden="true" />
                    {t('notes.delete')} <span className="sr-only">({dates.instant(note.created_at)})</span>
                  </Button>
                </div>
              ) : null}
            </li>
          ))}
        </ul>
      )}
      {writing ? (
        <NoteForm
          run={run}
          person={person}
          note={writing === 'new' ? null : writing}
          known={items}
          onClose={(reread) => {
            setWriting(null);
            if (reread) reload();
          }}
          onRefused={stale}
          onSaved={() => done(t(writing === 'new' ? 'notes.added' : 'notes.changed'))}
        />
      ) : null}
      {removing ? (
        <DeleteNote
          run={run}
          person={person}
          note={removing}
          onClose={(reread) => {
            setRemoving(null);
            if (reread) reload();
          }}
          onRefused={stale}
          onDeleted={() => done(t('notes.deleted'))}
        />
      ) : null}
    </div>
  );
}

/** Why nothing was saved, where the server says it; null = the usual words of the failure. */
function useRefusal() {
  const { t } = usePayrollTranslation();
  return (failure: ApiFailure | null): string | null => {
    if (!failure) return null;
    if (has(failure, 'RUN_NOT_OPEN')) return t('notes.err.closed');
    if (has(failure, 'STALE_VERSION')) return t('notes.err.stale');
    if (has(failure, 'TOO_MANY')) return t('notes.err.tooMany');
    if (failure.code === 'NOT_FOUND') return t('notes.err.gone');
    return null;
  };
}

function NoteForm({ run, person, note, known, onClose, onRefused, onSaved }: { run: PayrollRun; person: DrawerPerson; /** Null = a new one. */ note: RunNote | null; /** The notes before this one is saved. */ known: readonly RunNote[]; /** True: what is behind the form is out of date. */ onClose: (reread: boolean) => void; onRefused: (failure: ApiFailure) => void; onSaved: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const refusalOf = useRefusal();
  const [text, setText] = useState(note?.text ?? '');
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The note this form writes: the one it was opened for, or a new one once it is found to be saved. Never a second one. */
  const [own, setOwn] = useState(note);
  /** Every text that was sent without an answer: any of them may be what the server has. Of a new note also the ids from before the first try. */
  const [unanswered, setUnanswered] = useState<{ texts: readonly string[]; before: ReadonlySet<string> } | null>(null);
  const why = failure && unanswered && isUnsure(failure) ? t('notes.err.unknown') : refusalOf(failure);

  /** The note as it is on the server when an answer was lost; null = nothing of it arrived. `failed` = still not known. */
  async function findSent(sent: NonNullable<typeof unanswered>): Promise<{ failed: ApiFailure } | { note: RunNote | null }> {
    const now = await callApi(() => payrollApi.runNotes(client, run.id, person.id));
    if (!now.ok) return { failed: now.failure };
    const isSent = (one: RunNote) => sent.texts.includes(one.text);
    // Another text in it is the change of somebody else: the version stays the old one, so the server refuses to write over it.
    if (own) return { note: now.data.items.find((one) => isSent(one) && one.id === own.id && one.version > own.version) ?? null };
    const added = now.data.items.filter((one) => isSent(one) && !sent.before.has(one.id));
    if (added.length === 0) return { note: null };
    // A colleague may have added the very same words meanwhile: only a note of this user is the one that was sent (q1049-8).
    const me = await callApi(() => leaveApi.me(client));
    if (!me.ok) return { failed: me.failure };
    return { note: added.find((one) => (one.created_by?.id ?? null) === (me.data.employee_id ?? null)) ?? null };
  }

  async function submit() {
    const written = text.trim();
    const wrong = written === '' ? t('notes.err.required') : lengthOf(written) > MAX_NOTE ? t('notes.err.tooLong', { max: MAX_NOTE, n: lengthOf(written) }) : undefined;
    setError(wrong);
    if (wrong) return true;
    setSaving(true);
    setFailure(null);
    let target = own;
    if (unanswered) {
      const found = await findSent(unanswered);
      if ('failed' in found) {
        setSaving(false);
        setFailure(found.failed);
        return false;
      }
      if (found.note) {
        target = found.note;
        setOwn(target);
        // What was typed since then is a change of it.
        if (target.text === written) {
          setSaving(false);
          onSaved();
          return false;
        }
      }
    }
    const outcome = await callApi(() =>
      target ? payrollApi.changeRunNote(client, run.id, person.id, target.id, { text: written, expected_version: target.version }) : payrollApi.addRunNote(client, run.id, person.id, { text: written }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved();
      return false;
    }
    if (has(outcome.failure, 'INVALID_VALUE')) {
      setError(t('notes.err.invalid'));
      return true;
    }
    if (isUnsure(outcome.failure)) setUnanswered((prev) => ({ texts: [...(prev?.texts ?? []), written], before: prev?.before ?? new Set(known.map(({ id }) => id)) }));
    setFailure(outcome.failure);
    onRefused(outcome.failure);
    return false;
  }

  return (
    <DrawerForm
      title={t(note ? 'notes.editTitle' : 'notes.addTitle')}
      description={`${person.name} · ${monthLabel(run.month)}`}
      saving={saving}
      failure={why ? null : failure}
      unsaved={text.trim() !== (note?.text ?? '')}
      submitLabel={t('notes.save')}
      onClose={() => onClose(why !== null)}
      onSubmit={submit}
    >
      {why ? (
        <InlineMessage tone="danger" role="alert">
          {why}
        </InlineMessage>
      ) : null}
      <Field label={t('notes.text')} required hint={t('notes.hint')} error={error}>
        {(control) => (
          <textarea
            {...control}
            dir="auto"
            rows={6}
            className={textareaClasses}
            value={text}
            disabled={saving}
            onChange={(event) => {
              setText(event.target.value);
              setError(undefined);
            }}
          />
        )}
      </Field>
    </DrawerForm>
  );
}

function DeleteNote({ run, person, note, onClose, onRefused, onDeleted }: { run: PayrollRun; person: DrawerPerson; note: RunNote; onClose: (reread: boolean) => void; onRefused: (failure: ApiFailure) => void; onDeleted: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const refusalOf = useRefusal();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const why = refusalOf(failure);
  return (
    <FormDialog
      title={t('notes.deleteTitle')}
      description={t('notes.deleteText')}
      saving={saving}
      failure={why ? null : failure}
      hasErrors={false}
      submitLabel={t('notes.delete')}
      submitVariant="destructive"
      hideSubmit={why !== null}
      dismissLabel={why ? t('common.close') : undefined}
      onClose={() => onClose(why !== null)}
      onSubmit={async () => {
        setSaving(true);
        setFailure(null);
        const outcome = await callDelete(() => payrollApi.deleteRunNote(client, run.id, person.id, note.id, note.version));
        setSaving(false);
        // Already gone = the wanted result.
        if (outcome.ok || outcome.failure.code === 'NOT_FOUND') onDeleted();
        else {
          setFailure(outcome.failure);
          onRefused(outcome.failure);
        }
        return false;
      }}
    >
      {why ? (
        <InlineMessage tone="danger" role="alert">
          {why}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
