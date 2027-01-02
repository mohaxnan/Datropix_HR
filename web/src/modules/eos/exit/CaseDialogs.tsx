import { useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { exitApi } from './exitApi';
import { CANCEL_NOTE_MAX, CLOSE_NOTE_MAX, CLOSE_NOTE_MIN, CLOSE_REASONS, type ExitCancelReason, type ExitCase, type ExitCloseReason, cancelReasons, cancelRefusal, closeRefusal, confirmRefusal, hasCode, length } from './exitModel';
import { useCaseAction } from './useCaseAction';

interface DialogProps {
  exitCase: ExitCase;
  name: string;
  /** `unsure`: it is not known whether it was done, so the page is read anew. */
  onClose: (unsure: boolean) => void;
  onDone: (now: ExitCase) => void;
  /** `maybeMine`: an earlier try of his may be what changed it. */
  onMoved: (now: ExitCase, maybeMine: boolean) => void;
}

/** DRAFT → IN_PROGRESS. */
export function ConfirmDialog({ exitCase: c, name, onClose, onDone, onMoved }: DialogProps) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [refused, setRefused] = useState<string | null>(null);
  const { saving, failure, doubt, unsure, run } = useCaseAction(c, { onDone, onMoved });

  async function submit() {
    setRefused(null);
    await run(
      () => exitApi.confirm(client, c.id, c.version),
      (now) => now.status === 'IN_PROGRESS',
      (said) => {
        const why = confirmRefusal(said) ?? (said.code === 'VALIDATION_FAILED' ? 'incomplete' : null);
        setRefused(why ? `exit.confirm.refused.${why}` : null);
        return why !== null;
      },
    );
    return false;
  }

  return (
    <FormDialog title={t('exit.confirm.title', { name })} description={t('exit.confirm.text', { date: dates.civil(c.last_working_day) })} saving={saving} failure={failure} denied={t('exit.form.denied')} hasErrors={false} onClose={() => onClose(unsure)} onSubmit={submit} submitLabel={t('exit.confirm.submit')}>
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {(['settlement', 'plan', 'loans', ...(c.resignation_submitted_on ? (['accept'] as const) : [])] as const).map((key) => (
          <li key={key}>{t(`exit.confirm.does.${key}`)}</li>
        ))}
      </ul>
      <InlineMessage tone="warning">{t('exit.confirm.doesNot')}</InlineMessage>
      <Said doubt={doubt ? t(`exit.confirm.${doubt}`) : null} refused={refused ? t(refused) : null} />
    </FormDialog>
  );
}

/** An open case → CANCELLED, with the reason. Where his resignation was accepted, only its recorded withdrawal, with a note. */
export function CancelDialog({ exitCase: c, name, onClose, onDone, onMoved }: DialogProps) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [approved, setApproved] = useState(!!c.resignation_request_id);
  const reasons = cancelReasons(c, today, approved);
  const [reason, setReason] = useState<'' | ExitCancelReason>(approved ? 'WITHDRAWN' : '');
  const [note, setNote] = useState('');
  const [errors, setErrors] = useState<{ reason?: string; note?: string }>({});
  const [refused, setRefused] = useState<string | null>(null);
  const { saving, failure, doubt, unsure, run } = useCaseAction(c, { onDone, onMoved });

  async function submit() {
    const text = note.trim();
    const wrong = { ...(reason ? {} : { reason: 'form.required' }), ...(approved && !text ? { note: 'form.required' } : [...text].length > CANCEL_NOTE_MAX ? { note: 'form.tooLong' } : {}) };
    setErrors(wrong);
    setRefused(null);
    if (!reason || Object.keys(wrong).length > 0) return true;
    let invalid = false;
    await run(
      () => exitApi.cancel(client, c.id, { version: c.version, reason, note: text || null }),
      (now) => now.status === 'CANCELLED' && now.cancel_reason === reason,
      (said) => {
        if (hasCode(said, 'RESIGNATION_APPROVED_NEEDS_CASE')) {
          // His resignation was approved on this case: from here on only its withdrawal is offered.
          setApproved(true);
          setReason('WITHDRAWN');
        }
        const why = cancelRefusal(said);
        if (why) setRefused(`exit.cancel.refused.${why}`);
        else if (said.details.some(({ field }) => field === 'note')) {
          setErrors({ note: hasCode(said, 'REQUIRED') ? 'form.required' : 'form.tooLong' });
          invalid = true;
        } else return false;
        return true;
      },
    );
    return invalid;
  }

  return (
    <FormDialog
      title={t('exit.cancel.title', { name })}
      description={t(c.status === 'IN_PROGRESS' ? 'exit.cancel.textConfirmed' : 'exit.cancel.textDraft')}
      saving={saving}
      failure={failure}
      denied={t('exit.form.denied')}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(unsure)}
      onSubmit={submit}
      submitLabel={t('exit.cancel.submit')}
      submitVariant="destructive"
      dismissLabel={t('exit.cancel.keep')}
    >
      <Field label={t('exit.cancel.reason')} hint={approved ? t('exit.cancel.approvedHint') : undefined} required error={errors.reason ? t(errors.reason) : undefined}>
        {(control) => (
          <Select {...control} name="reason" value={reason} onChange={(event) => setReason(event.target.value as ExitCancelReason)}>
            {approved ? null : <option value="">{t('exit.cancel.pick')}</option>}
            {reasons.map((key) => (
              <option key={key} value={key}>
                {t(`exit.cancel.reasons.${key}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('exit.cancel.note')} hint={t(approved ? 'exit.cancel.noteHintApproved' : 'exit.cancel.noteHint', { max: CANCEL_NOTE_MAX })} required={approved} error={errors.note ? t(errors.note) : undefined}>
        {(control) => <Input {...control} name="note" value={note} onChange={(event) => setNote(event.target.value)} />}
      </Field>
      <Said doubt={doubt ? t(`exit.cancel.${doubt}`) : null} refused={refused ? t(refused) : null} />
    </FormDialog>
  );
}

/**
 * IN_PROGRESS → COMPLETED by hand, with what became of the amount the employee owed. `why` settled: nothing is owed and the
 * case was only left open, so there is no such question and the reason is OTHER.
 */
export function CloseDialog({ exitCase: c, name, why, onClose, onDone, onMoved }: DialogProps & { why: 'owes' | 'settled' }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const [reason, setReason] = useState<'' | ExitCloseReason>(why === 'settled' ? 'OTHER' : '');
  const [note, setNote] = useState('');
  const [errors, setErrors] = useState<{ reason?: string; note?: string }>({});
  const [refused, setRefused] = useState<string | null>(null);
  const { saving, failure, doubt, unsure, run } = useCaseAction(c, { onDone, onMoved });
  const wrongNote = (key: string) => t(key, { min: CLOSE_NOTE_MIN, max: CLOSE_NOTE_MAX });

  async function submit() {
    const text = note.trim();
    const size = length(text);
    const wrong = { ...(reason ? {} : { reason: 'form.required' }), ...(size === 0 ? { note: 'form.required' } : size < CLOSE_NOTE_MIN || size > CLOSE_NOTE_MAX ? { note: 'exit.close.noteLength' } : {}) };
    setErrors(wrong);
    setRefused(null);
    if (!reason || Object.keys(wrong).length > 0) return true;
    let invalid = false;
    await run(
      () => exitApi.close(client, c.id, { version: c.version, reason, note: text }),
      (now) => now.status === 'COMPLETED' && now.close_reason === reason && now.close_note === text,
      (said) => {
        const no = closeRefusal(said);
        if (no) setRefused(no);
        else if (said.details.some(({ field }) => field === 'note')) {
          setErrors({ note: 'exit.close.noteLength' });
          invalid = true;
        } else return false;
        return true;
      },
    );
    return invalid;
  }

  return (
    <FormDialog
      title={t('exit.close.title', { name })}
      description={t(`exit.close.text.${why}`)}
      saving={saving}
      failure={failure}
      denied={t('exit.form.denied')}
      hasErrors={Object.keys(errors).length > 0}
      // Nothing is owed any more: what the page shows is not how it stands.
      onClose={() => onClose(unsure || refused === 'NOTHING_OWED')}
      onSubmit={submit}
      submitLabel={t('exit.close.open')}
      submitDisabled={refused !== null}
      dismissLabel={t('exit.close.keep')}
    >
      {c.employee_owes ? (
        <p className="text-sm">
          {t('exit.close.owes')} <Money halalas={c.employee_owes} unit />
        </p>
      ) : null}
      {why === 'owes' ? (
        <Field label={t('exit.close.reason')} required error={errors.reason ? t(errors.reason) : undefined}>
          {(control) => (
            <Select {...control} name="reason" value={reason} onChange={(event) => setReason(event.target.value as ExitCloseReason)}>
              <option value="">{t('exit.close.pick')}</option>
              {CLOSE_REASONS.map((key) => (
                <option key={key} value={key}>
                  {t(`exit.close.reasons.${key}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      <Field label={t('exit.close.note')} hint={wrongNote(`exit.close.noteHint.${why}`)} required error={errors.note ? wrongNote(errors.note) : undefined}>
        {(control) => <textarea {...control} name="note" rows={3} className={textareaClasses} value={note} onChange={(event) => setNote(event.target.value)} />}
      </Field>
      <InlineMessage tone="info">{t('exit.close.only')}</InlineMessage>
      <Said doubt={doubt ? t(`exit.close.${doubt}`) : null} refused={refused ? t(`exit.close.refused.${refused}`) : null} />
    </FormDialog>
  );
}

function Said({ doubt, refused }: { doubt: string | null; refused: string | null }) {
  return (
    <>
      {doubt ? (
        <InlineMessage tone="warning" role="alert">
          {doubt}
        </InlineMessage>
      ) : null}
      {refused ? (
        <InlineMessage tone="danger" role="alert">
          {refused}
        </InlineMessage>
      ) : null}
    </>
  );
}
