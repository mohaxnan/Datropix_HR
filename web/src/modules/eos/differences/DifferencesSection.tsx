import { CircleCheckIcon, CircleMinusIcon, ClockIcon, type LucideIcon, TriangleAlertIcon } from 'lucide-react';
import { type RefObject, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { Badge, FormDialog } from '@/modules/approvals/approvalsUi';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { useDuration, useMonthLabel } from '@/modules/time/timeUi';
import { type DraftDialogProps, type DraftSectionProps, MadeBy, SaveNotes } from '../adjust/DraftParts';
import { useDraftSave } from '../adjust/useDraftSave';
import { eosApi } from '../eosApi';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { type ChoiceValues, REASON_MAX, REASON_MIN, type SettlementDifferenceLine, asksMinutes, checkChoice, choicesFor, linesOf, needsReason, shownDifferenceWarnings, stands } from './differencesModel';
import { useCause } from './useCause';

const TONES = { TAKEN: 'success', LEFT_OUT: 'muted', OVERTIME_OPEN: 'warning', CHANGED: 'danger', NOT_PRICED: 'warning', NOT_TAKEN_BACK: 'muted', IN_REVIEW: 'info' } as const;
const ICONS: Record<SettlementDifferenceLine['state'], LucideIcon> = { TAKEN: CircleCheckIcon, LEFT_OUT: CircleMinusIcon, OVERTIME_OPEN: TriangleAlertIcon, CHANGED: TriangleAlertIcon, NOT_PRICED: TriangleAlertIcon, NOT_TAKEN_BACK: CircleMinusIcon, IN_REVIEW: ClockIcon };

/** In words, because a sign alone is easily overlooked. */
export function SignedMoney({ amount }: { amount: number }) {
  const { t } = useEosTranslation();
  return (
    <>
      {t(amount < 0 ? 'openAttendance.toTake' : 'openAttendance.toPay')} <Money halalas={Math.abs(amount)} unit />
    </>
  );
}

/** Changed days of closed months that no run has: each is in the net unless it says otherwise, and in a draft HR can leave it out. */
export function DifferencesSection({ settlement: s, editable, headingRef, onOpen, onChange, onDone, onReload }: DraftSectionProps & { headingRef: RefObject<HTMLHeadingElement | null> }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const month = useMonthLabel();
  const cause = useCause();
  const duration = useDuration();
  const [asked, setAsked] = useState<SettlementDifferenceLine | null>(null);
  const lines = linesOf(s);
  const warnings = shownDifferenceWarnings(s);
  if (lines.length === 0 && warnings.length === 0 && !asked) return null;
  return (
    <section aria-labelledby="eos-differences" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm print:hidden">
      <h2 id="eos-differences" ref={headingRef} tabIndex={-1} className="text-base font-semibold">
        {t('differences.title')}
      </h2>
      <p className="text-muted-foreground">{t('differences.hint')}</p>
      {warnings.map((code) => (
        <InlineMessage key={code} tone="warning">
          {t(`differences.warning.${code}`)}
        </InlineMessage>
      ))}
      {lines.length > 0 ? (
        <ul className="divide-y divide-border">
          {lines.map((line) => (
            <li key={line.difference_id} className="flex flex-col gap-1 py-2">
              <div className="flex flex-wrap items-center justify-between gap-2 font-medium">
                <span>{dates.civil(line.work_date)}</span>
                <Badge tone={TONES[line.state]} icon={ICONS[line.state]}>{t(`differences.state.${line.state}`)}</Badge>
              </div>
              <p className="text-muted-foreground">
                {cause(line)} · {t('differences.sheetOf', { month: month(line.month) })}
              </p>
              {line.amount !== null ? (
                <p>
                  {line.amount === 0 ? t('differences.zero') : <SignedMoney amount={line.amount} />}
                </p>
              ) : null}
              {line.by_hand !== null && line.by_hand !== 0 ? (
                <p>
                  {t(line.by_hand > 0 ? 'openAttendance.handToPay' : 'openAttendance.handToTake')} <Money halalas={Math.abs(line.by_hand)} unit />. {line.state === 'NOT_TAKEN_BACK' && line.by_hand < 0 ? null : t('differences.handApart')}
                </p>
              ) : null}
              {line.overtime_waiting_minutes > 0 && (line.state === 'LEFT_OUT' || line.state === 'OVERTIME_OPEN') ? <p>{t('differences.waiting', { time: duration(line.overtime_waiting_minutes) })}</p> : null}
              {line.state === 'TAKEN' || line.state === 'LEFT_OUT' ? null : <p>{t(`differences.why.${line.state}`)}</p>}
              {line.choice ? (
                <>
                  {/* An answer of before stays in the choice when the overtime is gone: none of it is accepted then. */}
                  {line.choice.accepted_minutes !== null && line.state === 'TAKEN' && line.overtime_waiting_minutes > 0 ? <p>{t('differences.accepted', { number: line.choice.accepted_minutes })}</p> : null}
                  {line.choice.reason ? <p className="wrap-anywhere whitespace-pre-line">{t('months.because', { reason: line.choice.reason })}</p> : null}
                  <MadeBy by={line.choice.chosen_by} at={line.choice.chosen_at} />
                </>
              ) : null}
              {editable && choicesFor(line).length > 0 ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="self-start max-sm:h-11"
                  onClick={() => {
                    onOpen();
                    setAsked(line);
                  }}
                >
                  {t(line.state === 'TAKEN' || line.state === 'LEFT_OUT' ? 'differences.change' : 'differences.choose')} <span className="sr-only">{dates.civil(line.work_date)}</span>
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {asked ? (
        <ChoiceDialog
          key={asked.difference_id}
          settlement={s}
          line={asked}
          onRead={onChange}
          onDone={(now) => {
            setAsked(null);
            onDone(now, t('differences.done'));
          }}
          onClose={(inDoubt) => {
            setAsked(null);
            if (inDoubt) onReload();
          }}
        />
      ) : null}
    </section>
  );
}

/** `line`: as it was when the dialog was opened; the server refuses the choice when the day is another one by now. */
function ChoiceDialog({ settlement: s, line, onRead, onDone, onClose }: DraftDialogProps & { line: SettlementDifferenceLine }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const cause = useCause();
  const choices = choicesFor(line);
  const [values, setValues] = useState<ChoiceValues>({
    choice: choices.length === 1 ? choices[0]! : line.state === 'TAKEN' ? 'TAKE' : line.state === 'LEFT_OUT' ? 'LEAVE_OUT' : '',
    minutes: String(line.choice?.accepted_minutes ?? line.overtime_offered_minutes),
    reason: line.state === 'LEFT_OUT' ? (line.choice?.reason ?? '') : '',
  });
  const { saving, errors, setErrors, refused, failure, unsure, save } = useDraftSave({ settlement: s, fields: ['choice', 'accepted_minutes', 'reason'] as const, onRead, onDone });
  const set = (next: Partial<ChoiceValues>) => setValues((now) => ({ ...now, ...next }));

  function submit() {
    const { errors: wrong, body } = checkChoice(line, values);
    if (!body) {
      setErrors(wrong);
      return true;
    }
    return save(() => eosApi.chooseDifference(client, s.id, line.difference_id, body), (now) => stands(now, line.difference_id, body));
  }
  // The server's words for these fields are not those of an amount.
  const said = (field: 'choice' | 'accepted_minutes' | 'reason', otherwise: string) =>
    errors[field] ? t(errors[field] === 'form.required' ? 'form.required' : otherwise, { min: REASON_MIN, max: REASON_MAX, number: line.overtime_waiting_minutes }) : undefined;
  const wrongChoice = said('choice', 'form.invalid');

  return (
    <FormDialog
      title={t('differences.dialog', { date: dates.civil(line.work_date) })}
      description={
        <>
          {cause(line)}
          {line.amount !== null && line.amount !== 0 ? (
            <>
              {'. '}
              <SignedMoney amount={line.amount} />
            </>
          ) : null}
          . {t('differences.dialogText')}
        </>
      }
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(unsure)}
      onSubmit={submit}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.save')}
    >
      <SaveNotes unsure={unsure} refused={refused} />
      <fieldset disabled={unsure || saving} className="contents">
        <fieldset className="flex flex-col gap-1">
          <legend className="mb-1 text-sm font-medium">{t('differences.question')}</legend>
          {choices.map((one) => (
            <label key={one} className="flex items-center gap-2 text-sm max-md:min-h-11">
              <input type="radio" name="choice" className="size-4 accent-primary" aria-invalid={wrongChoice ? true : undefined} checked={values.choice === one} onChange={() => set({ choice: one })} />
              {t(`differences.how.${one}`)}
            </label>
          ))}
          {wrongChoice ? (
            <p role="alert" className="text-sm text-danger-fg">
              {wrongChoice}
            </p>
          ) : null}
        </fieldset>
        {line.state === 'NOT_PRICED' ? <InlineMessage tone="info">{t('differences.why.NOT_PRICED')}</InlineMessage> : null}
        {asksMinutes(line, values.choice) ? (
          <Field label={t('differences.minutes')} hint={t('differences.minutesHint', { number: line.overtime_waiting_minutes, offered: line.overtime_offered_minutes })} required error={said('accepted_minutes', 'differences.minutesRange')}>
            {(control) => <Input {...control} name="accepted_minutes" inputMode="numeric" dir="ltr" value={values.minutes} onChange={(event) => set({ minutes: event.target.value })} />}
          </Field>
        ) : null}
        {needsReason(line, values) ? (
          <Field label={t('adjust.reason')} hint={t('differences.reasonHint', { min: REASON_MIN, max: REASON_MAX })} required error={said('reason', 'differences.reasonLength')}>
            {(control) => <textarea {...control} name="reason" rows={3} className={textareaClasses} value={values.reason} onChange={(event) => set({ reason: event.target.value })} />}
          </Field>
        ) : null}
      </fieldset>
    </FormDialog>
  );
}
