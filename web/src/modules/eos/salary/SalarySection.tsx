import { CircleCheckIcon, CircleMinusIcon, InfoIcon, type LucideIcon, TriangleAlertIcon } from 'lucide-react';
import { type RefObject, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FormDialog } from '@/modules/approvals/approvalsUi';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { type DraftDialogProps, type DraftSectionProps, SaveNotes } from '../adjust/DraftParts';
import { useDraftSave } from '../adjust/useDraftSave';
import { eosApi } from '../eosApi';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { useSalaryLines } from './SalaryLines';
import { SALARY_REASON_MAX, SALARY_REASON_MIN, type SalaryDecision, type SalaryMonth, type SalaryStand, checkDecision, decisionsFor, inSentRun, isStuck, ranMeanwhile, salaryOf, sheetNotCounted, standOf, stands, whyLeftOut } from './salaryModel';

const LOOKS: Record<SalaryStand, { tone: 'success' | 'danger' | 'muted' | 'warning' | 'info'; icon: LucideIcon }> = {
  HERE: { tone: 'success', icon: CircleCheckIcon },
  STUCK: { tone: 'danger', icon: TriangleAlertIcon },
  LEFT_OUT: { tone: 'muted', icon: CircleMinusIcon },
  SKIPPED: { tone: 'warning', icon: TriangleAlertIcon },
  RUN: { tone: 'info', icon: InfoIcon },
  SENT_TOO_LONG: { tone: 'warning', icon: TriangleAlertIcon },
  TOO_LONG: { tone: 'warning', icon: TriangleAlertIcon },
};

/** The salary up to the last working day: each month that no run has paid, what it is made of, and whether this settlement pays it. */
export function SalarySection({ settlement: s, editable, headingRef, onOpen, onChange, onDone, onReload }: DraftSectionProps & { headingRef: RefObject<HTMLHeadingElement | null> }) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  const [asked, setAsked] = useState<SalaryMonth | null>(null);
  const months = salaryOf(s);
  const waiting = sheetNotCounted(s);
  const draft = s.status === 'DRAFT';
  return (
    <section aria-labelledby="eos-salary" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm print:hidden">
      <h2 id="eos-salary" ref={headingRef} tabIndex={-1} className="text-base font-semibold">
        {t('salary.title')}
      </h2>
      <p className="text-muted-foreground">{t('salary.hint')}</p>
      {draft && s.warnings.includes('SALARY_CHANGED') ? <InlineMessage tone="warning">{t('salary.changed')}</InlineMessage> : null}
      {draft && isStuck(s) ? <InlineMessage tone="warning">{t('salary.stuck')}</InlineMessage> : null}
      {ranMeanwhile(s) ? <InlineMessage tone="warning">{t('salary.runClosed')}</InlineMessage> : null}
      {months.length === 0 ? <p>{t(draft ? 'salary.noneDraft' : 'salary.none')}</p> : null}
      {months.length > 0 ? (
        <ul className="divide-y divide-border">
          {months.map((one) => (
            <li key={`${one.month}-${one.state}-${one.run_id ?? ''}`} className="flex flex-col gap-1 py-2">
              <MonthText one={one} draft={draft} waiting={one === waiting} />
              {editable && decisionsFor(one).length > 0 ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="self-start max-sm:h-11"
                  onClick={() => {
                    onOpen();
                    setAsked(one);
                  }}
                >
                  {t(standOf(one) === 'SKIPPED' ? 'salary.choose' : decisionsFor(one).length === 1 ? 'salary.leaveOut' : 'salary.change')} <span className="sr-only">{month(one.month)}</span>
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {asked ? (
        <DecisionDialog
          key={asked.month}
          settlement={s}
          one={asked}
          onRead={onChange}
          onDone={(now) => {
            setAsked(null);
            onDone(now, t('salary.done'));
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

/** `waiting`: his attendance was confirmed, and this calculation does not know it yet. */
function MonthText({ one, draft, waiting }: { one: SalaryMonth; draft: boolean; waiting: boolean }) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  const dates = useDateFormatters();
  const mayRun = usePermissions().can(PERMISSION.payrollRunRead);
  const all = useSalaryLines(one);
  const stand = standOf(one);
  const { tone, icon } = LOOKS[stand];
  const days = t('salary.days', { from: dates.civil(one.from), to: dates.civil(one.to) });
  // Of a month a run pays or that cannot be calculated there is no amount of ours.
  const counted = stand !== 'RUN' && stand !== 'TOO_LONG' && stand !== 'SENT_TOO_LONG' && one.problem === null;
  const lines = counted ? all : [];
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2 font-medium">
        <span>{month(one.month)}</span>
        <Badge tone={tone} icon={icon}>{t(`salary.stand.${stand}`)}</Badge>
      </div>
      <p className="text-muted-foreground">
        {days}
        {counted && one.month_days > 0 ? `. ${t('salary.paidDays', { paid: one.paid_days, of: one.month_days })}` : null}
      </p>
      {counted ? (
        <p className="font-medium">
          {t(one.amount < 0 ? 'salary.toTake' : 'salary.toPay')} <Money halalas={Math.abs(one.amount)} unit />
        </p>
      ) : null}
      {one.problem ? <p className={stand === 'STUCK' ? 'text-danger-fg' : undefined}>{t(`salary.problem.${one.problem}`)}</p> : null}
      {stand === 'HERE' || stand === 'STUCK' ? null : <p>{t(stand === 'LEFT_OUT' ? whyLeftOut(one) : `salary.why.${stand}`)}</p>}
      {draft && stand === 'STUCK' && one.problem === 'RUN_CLOSED' ? <p>{t('salary.runClosedWays')}</p> : null}
      {stand === 'SENT_TOO_LONG' && inSentRun(one) ? <p>{t('salary.sentBefore')}</p> : null}
      {one.reason ? <p className="wrap-anywhere whitespace-pre-line">{t('months.because', { reason: one.reason })}</p> : null}
      {counted ? (
        <>
          <p>
            {t(waiting ? 'salary.sheetSince.month' : `salary.attendance.${one.attendance}`)}
            {one.attendance_to !== null && one.attendance_to < one.to ? ` ${t('salary.attendanceTo', { date: dates.civil(one.attendance_to) })}` : null}
          </p>
          {one.outside_amount > 0 ? (
            <p>
              {t('salary.outside')} <Money halalas={one.outside_amount} unit />{stand === 'HERE' ? `. ${t('salary.outsideHere')}` : null}
            </p>
          ) : null}
          {one.kept_back > 0 ? (
            <p>
              {t('salary.keptBack')} <Money halalas={one.kept_back} unit />{stand === 'HERE' ? `. ${t('salary.keptBackHere')}` : null}
            </p>
          ) : null}
          {one.held_amount > 0 ? (
            <p>
              {t('salary.held')} <Money halalas={one.held_amount} unit />
            </p>
          ) : null}
        </>
      ) : null}
      {one.bank_file_exported ? <p className="text-warning-fg">{t('salary.bankFile')}</p> : null}
      {lines.length > 0 ? (
        <details>
          <summary className="inline-flex cursor-pointer items-center text-primary underline-offset-4 hover:underline max-sm:min-h-11">
            {t('salary.lines')} <span className="sr-only">{month(one.month)}</span>
          </summary>
          <dl className="mt-1 max-w-md divide-y divide-border">
            {lines.map(({ key, name, amount }) => (
              <div key={key} className="flex items-baseline justify-between gap-4 py-1">
                <dt className="text-muted-foreground">{name}</dt>
                <dd>
                  <Money halalas={amount} />
                </dd>
              </div>
            ))}
          </dl>
        </details>
      ) : null}
      {one.run_id && mayRun ? (
        <Link href={PAYROLL_PATHS.run(one.run_id)} className="inline-flex items-center self-start text-primary underline-offset-4 hover:underline max-sm:min-h-11">
          {t('months.openRun')} <span className="sr-only">{month(one.month)}</span>
        </Link>
      ) : null}
    </>
  );
}

/** `one`: as it was when the dialog was opened; another amount by now is refused. */
function DecisionDialog({ settlement: s, one, onRead, onDone, onClose }: DraftDialogProps & { one: SalaryMonth }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const label = useMonthLabel()(one.month);
  const stand = standOf(one);
  const choices = decisionsFor(one);
  const [decision, setDecision] = useState<SalaryDecision | ''>(choices.length === 1 ? choices[0]! : stand === 'HERE' ? 'PAY' : stand === 'LEFT_OUT' ? 'LEAVE_OUT' : '');
  const [reason, setReason] = useState(one.reason ?? '');
  const { saving, errors, setErrors, refused, failure, unsure, save } = useDraftSave({ settlement: s, fields: ['decision', 'reason'] as const, onRead, onDone });

  function submit() {
    const { errors: wrong, body } = checkDecision(one, decision, reason);
    if (!body) {
      setErrors(wrong);
      return true;
    }
    return save(() => eosApi.decideSalaryMonth(client, s.id, one.month, body), (now) => stands(now, one.month, body));
  }
  // The server's words for these fields are not those of an amount.
  const said = (field: 'decision' | 'reason', otherwise: string) => (errors[field] ? t(errors[field] === 'form.required' ? 'form.required' : otherwise, { min: SALARY_REASON_MIN, max: SALARY_REASON_MAX }) : undefined);
  const wrongChoice = said('decision', 'form.invalid');

  return (
    <FormDialog
      title={t('salary.dialog', { month: label })}
      description={t('salary.dialogText')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(unsure)}
      onSubmit={submit}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.save')}
    >
      <SaveNotes unsure={unsure} refused={refused === 'adjust.refused.AMOUNTS_CHANGED' ? 'salary.amountChanged' : refused} />
      <fieldset disabled={unsure || saving} className="contents">
        <fieldset className="flex flex-col gap-1">
          <legend className="mb-1 text-sm font-medium">{t('salary.question')}</legend>
          {choices.map((choice) => (
            <label key={choice} className="flex items-center gap-2 text-sm max-md:min-h-11">
              <input type="radio" name="decision" className="size-4 accent-primary" aria-invalid={wrongChoice ? true : undefined} checked={decision === choice} onChange={() => setDecision(choice)} />
              {t(`salary.how.${choice}`)}
            </label>
          ))}
          {wrongChoice ? (
            <p role="alert" className="text-sm text-danger-fg">
              {wrongChoice}
            </p>
          ) : null}
        </fieldset>
        {decision === 'PAY' && one.problem ? <InlineMessage tone="warning">{t(`salary.problem.${one.problem}`)} {t('salary.stuck')}</InlineMessage> : null}
        {decision === 'LEAVE_OUT' ? (
          <>
            <InlineMessage tone="info">{t(whyLeftOut(one))}</InlineMessage>
            <Field label={t('adjust.reason')} hint={t('differences.reasonHint', { min: SALARY_REASON_MIN, max: SALARY_REASON_MAX })} required error={said('reason', 'salary.reasonLength')}>
              {(control) => <textarea {...control} name="reason" rows={3} className={textareaClasses} value={reason} onChange={(event) => setReason(event.target.value)} />}
            </Field>
          </>
        ) : null}
      </fieldset>
    </FormDialog>
  );
}
