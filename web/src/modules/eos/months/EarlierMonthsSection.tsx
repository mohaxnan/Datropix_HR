import { type RefObject, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { formatSar } from '@/modules/payroll/payrollModel';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { type DraftDialogProps, MadeBy, SaveNotes } from '../adjust/DraftParts';
import { isOutside } from '../adjust/adjustModel';
import { useDraftSave } from '../adjust/useDraftSave';
import { eosApi } from '../eosApi';
import type { AnsweredEarlierMonth, EarlierMonthAnswerInput, Settlement } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { MONTH_REASON_MAX, MONTH_REASON_MIN, additionsOf, answeredOf, mayAnswerAgain, owedOf, stageOf, stands, standsNow } from './monthsModel';

/**
 * Months from before that no run has paid, and how each is settled: paid outside, or by an addition of this settlement. Without
 * an answer it is not sent or not paid. Nothing is calculated here.
 */
export function EarlierMonthsSection({
  settlement: s,
  rest,
  mayChange,
  headingRef,
  onOpen,
  onChange,
  onDone,
  onReload,
}: {
  settlement: Settlement;
  /** After a change the months are read anew: until then the lists are empty, and that says nothing. */
  rest: 'known' | 'reading' | 'unread';
  /** He manages settlements and this is not his own. */
  mayChange: boolean;
  headingRef: RefObject<HTMLHeadingElement | null>;
  onOpen: () => void;
  onChange: (now: Settlement) => void;
  onDone: (now: Settlement, said: string) => void;
  onReload: () => void;
}) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  const mayRun = usePermissions().can(PERMISSION.payrollRunRead);
  const [asked, setAsked] = useState<string | null>(null);
  const [owed, answered] = [owedOf(s), answeredOf(s)];
  const none = owed.length === 0 && answered.length === 0;
  const [stood, setStood] = useState(!none);
  if (rest === 'known' && stood === none) setStood(!none);
  const unknown = none && rest !== 'known' && stood;
  if (none && asked === null && !unknown) return null;
  const ask = (one: string) => {
    onOpen();
    setAsked(one);
  };
  const button = (one: string, label: string) => (
    <Button type="button" variant="outline" size="sm" className="self-start max-sm:h-11" onClick={() => ask(one)}>
      {t(label)} <span className="sr-only">{month(one)}</span>
    </Button>
  );
  return (
    <section aria-labelledby="eos-months" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm print:hidden">
      <h2 id="eos-months" ref={headingRef} tabIndex={-1} className="text-base font-semibold">
        {t('months.title')}
      </h2>
      <p className="text-muted-foreground">{t('months.hint')}</p>
      {unknown ? <p role="status">{t(rest === 'reading' ? 'months.reading' : 'months.unread')}</p> : null}
      {s.warnings.includes('EARLIER_MONTH_PAID_LESS') ? <InlineMessage tone="warning">{t('months.paidLess')}</InlineMessage> : null}
      {owed.length > 0 ? (
        <section aria-label={t('months.owed')}>
          <h3 className="font-semibold">{t('months.owed')}</h3>
          <ul className="divide-y divide-border">
            {owed.map((one) => (
              <li key={one.month} className="flex flex-col gap-1 py-2">
                <p className="flex flex-wrap justify-between gap-2 font-medium">
                  {month(one.month)}
                  {one.amount !== null ? <Money halalas={one.amount} unit /> : null}
                </p>
                <p>{t(`months.state.${one.state}`)}{one.state === 'RUN_NOT_LOCKED' ? null : ` ${t(`months.stops.${one.state}.${stageOf(s)}`)}`}</p>
                {one.run_id && mayRun ? (
                  <Link href={PAYROLL_PATHS.run(one.run_id)} className="inline-flex items-center self-start text-primary underline-offset-4 hover:underline max-sm:min-h-11">
                    {t('months.openRun')} <span className="sr-only">{month(one.month)}</span>
                  </Link>
                ) : null}
                {mayChange && one.state !== 'RUN_NOT_LOCKED' ? button(one.month, 'months.answer') : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {answered.length > 0 ? (
        <section aria-label={t('months.answered')}>
          <h3 className="font-semibold">{t('months.answered')}</h3>
          <ul className="divide-y divide-border">
            {answered.map((one) => (
                <li key={one.month} className="flex flex-col gap-1 py-2">
                  <p className="font-medium">{month(one.month)}</p>
                  <AnswerText settlement={s} one={one} />
                  {mayChange && mayAnswerAgain(s, one) ? button(one.month, 'months.change') : null}
                </li>
            ))}
          </ul>
        </section>
      ) : null}
      {asked ? (
        <AnswerDialog
          key={asked}
          settlement={s}
          month={asked}
          onRead={onChange}
          onDone={(now) => {
            setAsked(null);
            onDone(now, t('months.done'));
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

/** How a month was answered, with the addition, the reason, who and when. */
function AnswerText({ settlement: s, one }: { settlement: Settlement; one: AnsweredEarlierMonth }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const entry = additionsOf(s).find(({ id }) => id === one.entry_id);
  // Outside the settlement: its payment says nothing about this money.
  const how = entry && isOutside(entry) ? 'months.byHand' : s.payment && one.entry_id ? 'months.paidHere' : `months.how.${one.answer}`;
  return (
    <>
      <p>
        {t(how)}
        {one.entry_id ? (
          <>
            {': '}
            {entry ? `${pick(entry.name_ar, entry.name_en ?? '')} ` : null}
            {one.entry_amount !== null ? <Money halalas={one.entry_amount} unit /> : null}
            {answeredOf(s).filter(({ entry_id }) => entry_id === one.entry_id).length > 1 ? ` (${t('months.shared')})` : null}
          </>
        ) : null}
      </p>
      {one.run_amount !== null ? (
        <p>
          {t('months.runAmount')} <Money halalas={one.run_amount} unit />
        </p>
      ) : null}
      <p className="wrap-anywhere whitespace-pre-line">{t('months.because', { reason: one.reason })}</p>
      {one.from_cancelled ? <p className="text-warning-fg">{t('months.fromCancelled')}</p> : null}
      <MadeBy by={one.answered_by} at={one.answered_at} />
    </>
  );
}

const ANSWERS = ['PAID_OUTSIDE', 'IN_SETTLEMENT'] as const;

function AnswerDialog({ settlement: s, month, onRead, onDone, onClose }: DraftDialogProps & { month: string }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const label = useMonthLabel()(month);
  const pick = usePick();
  const [before] = useState(() => answeredOf(s).find((one) => one.month === month));
  /** What the answer replaces: the one before it, or the decision that a run pays the month. */
  const [replaces] = useState(() => before?.id ?? owedOf(s).find((one) => one.month === month)?.decision_id ?? null);
  const [how, setHow] = useState<'' | EarlierMonthAnswerInput['answer']>(before?.answer ?? '');
  const [entry, setEntry] = useState(before?.entry_id ?? '');
  const [reason, setReason] = useState(before?.reason ?? '');
  const { saving, errors, setErrors, refused, failure, unsure, save } = useDraftSave({ settlement: s, fields: ['answer', 'entry_id', 'reason'] as const, onRead, onDone });
  const additions = additionsOf(s);
  const draft = s.status === 'DRAFT';
  const here = how === 'IN_SETTLEMENT';
  // An addition deleted meanwhile is not chosen any more.
  const picked = additions.find(({ id }) => id === entry);
  const chosen = picked?.id ?? '';

  function submit() {
    const text = reason.trim();
    const size = [...text].length;
    const wrong = {
      ...(how ? {} : { answer: 'form.required' }),
      ...(here && !chosen ? { entry_id: 'form.required' } : {}),
      ...(size === 0 ? { reason: 'form.required' } : size < MONTH_REASON_MIN || size > MONTH_REASON_MAX ? { reason: 'months.reasonLength' } : {}),
    };
    if (!how || Object.keys(wrong).length > 0) {
      setErrors(wrong);
      return true;
    }
    const body: EarlierMonthAnswerInput = { answer: how, entry_id: here ? chosen : null, reason: text, replaces };
    return save(() => eosApi.answerMonth(client, s.id, month, body), (now) => stands(now, month, body));
  }
  /** What was decided while this dialog was open, as it was read after the refusal. */
  const moved = refused === 'adjust.refused.ANSWERED_MEANWHILE' ? standsNow(s, month, replaces) : null;
  // Under the fields of this form the server's words mean something else than under those of an amount.
  const said = (field: 'answer' | 'entry_id' | 'reason', otherwise: string) => (errors[field] ? t(errors[field] === 'form.required' ? 'form.required' : otherwise, { min: MONTH_REASON_MIN, max: MONTH_REASON_MAX }) : undefined);

  return (
    <FormDialog
      title={t('months.dialog', { month: label })}
      description={t('months.dialogText')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(unsure)}
      onSubmit={submit}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.save')}
    >
      <SaveNotes unsure={unsure} refused={moved && moved.kind !== 'ANSWERED' ? `months.moved.${moved.kind}` : refused} />
      {moved?.kind === 'RUN_PAYS' && moved.amount !== null ? (
        <p className="text-sm">
          {t('months.moved.amount')} <Money halalas={moved.amount} unit />
        </p>
      ) : null}
      {moved?.kind === 'ANSWERED' ? (
        <div className="flex flex-col gap-1 rounded-input border border-border p-3 text-sm">
          <p className="font-medium">{t('months.nowStands')}</p>
          <AnswerText settlement={s} one={moved.answer} />
        </div>
      ) : null}
      <fieldset disabled={unsure || saving} className="contents">
        <Field label={t('months.question')} hint={draft ? undefined : t('months.sentHint')} required error={said('answer', 'form.invalid')}>
          {(control) => (
            <Select {...control} name="answer" value={how} onChange={(event) => setHow(event.target.value as typeof how)}>
              <option value="">{t('months.pick')}</option>
              {ANSWERS.filter((one) => draft || one === 'PAID_OUTSIDE').map((one) => (
                <option key={one} value={one}>
                  {t(`months.how.${one}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {here && additions.length === 0 ? <InlineMessage tone="info">{t('months.addFirst')}</InlineMessage> : null}
        {here && additions.length > 0 ? (
          <Field label={t('months.entry')} hint={t('months.entryHint')} required error={said('entry_id', 'months.entryGone')}>
            {(control) => (
              <Select {...control} name="entry_id" value={chosen} onChange={(event) => setEntry(event.target.value)}>
                <option value="">{t('months.pick')}</option>
                {additions.map((one) => (
                  <option key={one.id} value={one.id}>
                    {t('months.entryOption', { name: pick(one.name_ar, one.name_en ?? ''), amount: formatSar(one.amount) })}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
        {here && picked && isOutside(picked) ? <p className="text-sm">{t('months.byHand')}</p> : null}
        <Field label={t('adjust.reason')} hint={t('months.reasonHint', { min: MONTH_REASON_MIN, max: MONTH_REASON_MAX })} required error={said('reason', 'months.reasonLength')}>
          {(control) => <textarea {...control} name="reason" rows={3} className={textareaClasses} value={reason} onChange={(event) => setReason(event.target.value)} />}
        </Field>
      </fieldset>
    </FormDialog>
  );
}
