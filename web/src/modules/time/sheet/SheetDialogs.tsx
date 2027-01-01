import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { RadioGroup, textareaClasses } from '../scheduleUi';
import { saudiTimeOf } from '../timeModel';
import { timeApi } from '../timeApi';
import { sheetApi } from './sheetApi';
import {
  type ActionCode,
  REASON_ACTIONS,
  REASON_MAX,
  REFUSAL_CODES,
  type TimeErrors,
  acceptNeedsReason,
  minutesProblem,
  missingPunches,
  missingTimes,
  offerDiffers,
  offeredOf,
  opinionsFor,
  outIsNextDay,
  reasonProblem,
  timeProblems,
} from './sheetModel';
import type { SheetEmployee, SheetItem, SheetOpinion, SheetOpinionCode } from './sheetTypes';
import { useSheet, useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

/** The refusal's own sentence, or undefined when only the general save message fits. */
export function useRefusalText() {
  const { t } = useSheetTranslation();
  return (code: string | null | undefined): string | undefined =>
    code && REFUSAL_CODES.has(code) ? t(`refused.${code as 'OWN_RECORD'}`) : undefined;
}

function ReasonField({
  value,
  error,
  onChange,
  required = true,
}: {
  value: string;
  error?: string;
  onChange: (value: string) => void;
  /** False only where the offered overtime is accepted as it is (T-0207). */
  required?: boolean;
}) {
  const { t } = useSheetTranslation();
  return (
    <Field label={t('reason.label')} required={required} hint={required ? t('reason.hint') : t('reason.hintOffer')} error={error}>
      {(control) => (
        <Input {...control} name="reason" autoComplete="off" maxLength={REASON_MAX} value={value} onChange={(event) => onChange(event.target.value)} />
      )}
    </Field>
  );
}

/** What a save answers to a dialog: done, or the refusal and the row as it is now. */
export type SaveAnswer = { ok: true } | { ok: false; failure: ApiFailure; code: string | null; fresh: SheetItem | null };

/**
 * A decision that needs a reason, and minutes when only a part of the overtime is accepted. If the day
 * changed meanwhile, the typed values stay and the new facts are shown: the next save is made on them.
 */
export function ReasonDialog({
  item: opened,
  action,
  onSave,
  onClose,
}: {
  item: SheetItem;
  action: ActionCode;
  onSave: (item: SheetItem, fields: { reason: string; minutes?: number }) => Promise<SaveAnswer>;
  onClose: () => void;
}) {
  const { t } = useSheetTranslation();
  const { sheet } = useSheet();
  const text = useSheetText();
  const refusalText = useRefusalText();
  const [item, setItem] = useState(opened);
  const [changed, setChanged] = useState(false);
  const [reason, setReason] = useState('');
  const part = action === 'ACCEPT_PART';
  const computed = item.overtime?.minutes ?? 0;
  const offered = offeredOf(item);
  // With an approved request the offer is where HR starts (T-0207); without one nothing is proposed.
  const [minutes, setMinutes] = useState(part && offerDiffers(item) ? String(offered) : '');
  const [errors, setErrors] = useState<{ reason?: string; minutes?: string }>({});
  const [refusal, setRefusal] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const badMinutesNow = part ? minutesProblem(minutes, computed) : null;
  // Only the offer may be accepted without a reason.
  const needsReason = !part || badMinutesNow !== null || acceptNeedsReason(item, Number(minutes));

  async function submit(): Promise<boolean> {
    const badReason = needsReason || reason.trim() ? reasonProblem(reason) : null;
    const badMinutes = badMinutesNow;
    setErrors({
      ...(badReason ? { reason: t(badReason as 'form.reasonRequired') } : {}),
      ...(badMinutes ? { minutes: t(badMinutes as 'form.minutesRange') } : {}),
    });
    setFailure(null);
    setRefusal(null);
    if (badReason || badMinutes) return true;
    setSaving(true);
    const answer = await onSave(item, { reason, ...(part ? { minutes: Number(minutes) } : {}) });
    setSaving(false);
    if (answer.ok) return false;
    if (answer.fresh) {
      setItem(answer.fresh);
      setChanged(true);
      return false;
    }
    const sentence = refusalText(answer.code);
    if (sentence) setRefusal(sentence);
    else setFailure(answer.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('act.for', { action: t(`act.${action}`), subject: text.subject(item) })}
      description={text.facts(item)}
      saving={saving}
      failure={failure}
      hasErrors={Boolean(errors.reason ?? errors.minutes)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`act.${action}`)}
    >
      {changed ? (
        <InlineMessage tone="warning" role="alert">
          {t('form.changedWhileOpen', { facts: text.facts(item) })}
        </InlineMessage>
      ) : null}
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal}
        </InlineMessage>
      ) : null}
      {item.own_record ? <InlineMessage tone="warning">{t('own.owner')}</InlineMessage> : null}
      {action === 'REFUSE' ? <InlineMessage tone="warning">{t('ot.refuseNote')}</InlineMessage> : null}
      {action === 'NOT_WORKED' ? <InlineMessage tone="warning">{t('form.notWorkedNote')}</InlineMessage> : null}
      {part ? (
        <Field
          label={t('form.minutes')}
          required
          hint={offerDiffers(item) ? t('form.minutesHintOffer', { n: computed, offer: offered }) : t('form.minutesHint', { n: computed })}
          error={errors.minutes}
        >
          {(control) => (
            <Input
              {...control}
              name="minutes"
              inputMode="numeric"
              dir="ltr"
              autoComplete="off"
              className="max-w-40"
              value={minutes}
              onChange={(event) => setMinutes(toLatinDigits(event.target.value).trim())}
            />
          )}
        </Field>
      ) : null}
      <ReasonField value={reason} error={errors.reason} onChange={setReason} required={needsReason} />
      <p className="text-xs text-muted-foreground">{t(`pay.note.${sheet.policy.attendance_source}`)}</p>
    </FormDialog>
  );
}

/** «إكمال الوقت»: the known time read-only, the missing one typed; saved as manual punches with the reason. */
export function CompleteTimeDialog({ item, onDone, onClose }: { item: SheetItem; onDone: () => void; onClose: () => void }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const text = useSheetText();
  const refusalText = useRefusalText();
  const [values, setValues] = useState({ in: '', out: '' });
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<TimeErrors & { reason?: string }>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  /** Punches already stored by an earlier attempt that failed half-way. */
  const [stored, setStored] = useState<readonly string[]>([]);
  const missing = missingTimes(item);
  const nextDay = outIsNextDay(item, values);

  async function submit(): Promise<boolean> {
    const badReason = reasonProblem(reason);
    const found = { ...timeProblems(item, values), ...(badReason ? { reason: badReason } : {}) };
    setErrors(found);
    setFailure(null);
    setRefusal(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const done = [...stored];
    for (const punch of missingPunches(item, values, reason)) {
      const id = `${punch.direction}|${punch.punched_at}`;
      if (done.includes(id)) continue;
      const outcome = await callApi(() => timeApi.createPunch(client, punch));
      if (!outcome.ok) {
        setSaving(false);
        setStored(done);
        const sentence = refusalText(outcome.failure.details[0]?.code);
        if (sentence) setRefusal(sentence);
        else setFailure(outcome.failure);
        return false;
      }
      done.push(id);
    }
    setSaving(false);
    onDone();
    return false;
  }

  const side = (key: 'in' | 'out') => {
    const known = key === 'in' ? item.check_in : item.check_out;
    const marker = key === 'out' && nextDay ? t('form.nextDay') : undefined;
    if (!missing[key]) {
      return (
        <Field label={t(`form.${key}`)} hint={[t('form.known'), marker].filter(Boolean).join(' · ')}>
          {(control) => <Input {...control} readOnly dir="ltr" value={known ? saudiTimeOf(known) : ''} className="bg-muted" />}
        </Field>
      );
    }
    const error = errors[key];
    return (
      <Field label={t(`form.${key}`)} required hint={marker} error={error ? t(error as 'form.timeRequired') : undefined}>
        {(control) => (
          <Input
            {...control}
            type="time"
            name={key}
            dir="ltr"
            value={values[key]}
            onChange={(event) => setValues((prev) => ({ ...prev, [key]: event.target.value }))}
          />
        )}
      </Field>
    );
  };

  return (
    <FormDialog
      title={t('act.for', { action: t('act.COMPLETE_TIME'), subject: text.subject(item) })}
      description={t('form.timeNote')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal}
        </InlineMessage>
      ) : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {side('in')}
        {side('out')}
      </div>
      <ReasonField value={reason} error={errors.reason ? t(errors.reason as 'form.reasonRequired') : undefined} onChange={setReason} />
    </FormDialog>
  );
}

/** The manager's answer with a note for HR (the two answers alone are one click on the row). */
export function OpinionDialog({ item, onSaved, onClose }: { item: SheetItem; onSaved: (opinion: SheetOpinion) => void; onClose: () => void }) {
  const { t } = useSheetTranslation();
  const { sheetKey } = useSheet();
  const client = useApiClient();
  const text = useSheetText();
  const refusalText = useRefusalText();
  const answers = opinionsFor(item) ?? ['DID_NOT_ATTEND', 'WORKED_OR_EXCUSED'];
  const [opinion, setOpinion] = useState<SheetOpinionCode>(item.opinion?.opinion ?? answers[0]);
  const [note, setNote] = useState(item.opinion?.note ?? '');
  const [error, setError] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    setError(null);
    setFailure(null);
    const trimmed = note.trim();
    if ([...trimmed].length > REASON_MAX) {
      setError(t('opinion.noteLength'));
      return true;
    }
    setSaving(true);
    const outcome = await callApi(() =>
      sheetApi.giveOpinion(client, sheetKey, {
        employee_id: item.employee.id,
        work_date: item.work_date,
        opinion,
        ...(trimmed ? { note: trimmed } : {}),
      }),
    );
    setSaving(false);
    if (outcome.ok) onSaved(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }

  const refusal = refusalText(failure?.details[0]?.code);
  return (
    <FormDialog
      title={t('opinion.title', { subject: text.subject(item) })}
      description={text.facts(item)}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={error !== null}
      onClose={onClose}
      onSubmit={submit}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal}
        </InlineMessage>
      ) : null}
      <RadioGroup
        legend={t('opinion.answer')}
        name="opinion"
        value={opinion}
        options={answers.map((value) => ({ value, label: t(`opinion.${value}`) }))}
        onChange={setOpinion}
      />
      <Field label={t('opinion.noteLabel')} hint={t('opinion.noteHint')} error={error ?? undefined}>
        {(control) => (
          <textarea {...control} name="note" rows={3} className={textareaClasses} value={note} onChange={(event) => setNote(event.target.value)} />
        )}
      </Field>
    </FormDialog>
  );
}

/** «إبقاؤه خارج الكشف»: the dialog says what it means for the salary. */
export function ExcludeDialog({ person, onDone, onClose }: { person: SheetEmployee['employee']; onDone: () => void; onClose: () => void }) {
  const { t } = useSheetTranslation();
  const { sheet, sheetKey } = useSheet();
  const client = useApiClient();
  const text = useSheetText();
  const refusalText = useRefusalText();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    const problem = reasonProblem(reason);
    setError(problem);
    setFailure(null);
    if (problem) return true;
    setSaving(true);
    const outcome = await callApi(() => sheetApi.exclude(client, sheetKey, person.id, reason.trim()));
    setSaving(false);
    if (outcome.ok) onDone();
    else setFailure(outcome.failure);
    return false;
  }

  const refusal = refusalText(failure?.details[0]?.code);
  return (
    <FormDialog
      title={t('exclude.title', { name: text.name(person) })}
      description={t('exclude.note')}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={error !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('act.exclude')}
    >
      {sheet.policy.attendance_source === 'CONFIRMED_SHEET' ? null : <InlineMessage tone="info">{t('exclude.when')}</InlineMessage>}
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal}
        </InlineMessage>
      ) : null}
      <ReasonField value={reason} error={error ? t(error as 'form.reasonRequired') : undefined} onChange={setReason} />
    </FormDialog>
  );
}

/**
 * The summary before saving many rows (spec §6.2). Absences on a day the device may have been down ask a
 * second time. `onSave` answers the failure of the whole call; results per row are shown on the rows.
 */
export function BulkDialog({
  items,
  action,
  onSave,
  onClose,
}: {
  items: readonly SheetItem[];
  action: ActionCode;
  onSave: (reason: string) => Promise<ApiFailure | null>;
  onClose: () => void;
}) {
  const { t } = useSheetTranslation();
  const { sheet } = useSheet();
  const text = useSheetText();
  const refusalText = useRefusalText();
  const needsReason = REASON_ACTIONS.has(action);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [asked, setAsked] = useState(false);
  const days = new Set(items.map((item) => `${item.employee.id}|${item.work_date}`)).size;
  const people = new Set(items.map((item) => item.employee.id)).size;
  // "Accept" takes the offer of each row (T-0207), so the sum is of the offers.
  const minutes = items.reduce((sum, item) => sum + (action === 'ACCEPT' ? offeredOf(item) : (item.overtime?.minutes ?? 0)), 0);
  const limited = action === 'ACCEPT' && items.some(offerDiffers);
  const suspicious =
    action === 'CONFIRM_ABSENCE'
      ? sheet.suspicious_days.map((day) => day.date).filter((date) => items.some((item) => item.work_date === date))
      : [];

  async function submit(): Promise<boolean> {
    const problem = needsReason ? reasonProblem(reason) : null;
    setError(problem);
    setFailure(null);
    if (problem) return true;
    if (suspicious.length > 0 && !asked) {
      setAsked(true);
      return false;
    }
    setSaving(true);
    const outcome = await onSave(reason);
    setSaving(false);
    if (outcome) setFailure(outcome);
    return false;
  }

  const refusal = refusalText(failure?.details[0]?.code);
  return (
    <FormDialog
      title={t('bulk.title', { action: t(`act.${action}`), rows: t('decide.rows', { count: items.length }) })}
      description={t('bulk.summary', {
        action: t(`act.${action}`),
        days: t('unit.days', { count: days }),
        people: t('unit.employees', { count: people }),
      })}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={error !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={asked ? t('suspicious.yes') : t(`act.${action}`)}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal}
        </InlineMessage>
      ) : null}
      {minutes > 0 ? <p className="text-sm">{t(action === 'ACCEPT' ? 'bulk.accepting' : 'bulk.minutes', { value: text.duration(minutes) })}</p> : null}
      {limited ? <p className="text-sm text-muted-foreground">{t('ot.bulkOffer')}</p> : null}
      {action === 'REFUSE' ? <InlineMessage tone="warning">{t('ot.refuseNote')}</InlineMessage> : null}
      {asked ? (
        <InlineMessage tone="warning" role="alert">
          {t('suspicious.again', { dates: suspicious.map(text.day).join(' · ') })}
        </InlineMessage>
      ) : null}
      {needsReason ? (
        <ReasonField value={reason} error={error ? t(error as 'form.reasonRequired') : undefined} onChange={setReason} />
      ) : null}
      <p className="text-xs text-muted-foreground">{t(`pay.note.${sheet.policy.attendance_source}`)}</p>
    </FormDialog>
  );
}
