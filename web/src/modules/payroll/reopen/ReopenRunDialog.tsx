import { useEffect, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { ReasonField } from '@/modules/people/reviews/ReasonField';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { refusalClasses } from '../skip/skipModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import {
  CORRECT_INSTEAD,
  REOPEN_REASON,
  type ReopenRefusal,
  asksBankFile,
  bankFileExported,
  reasonLength,
  reasonProblem,
  reasonRefused,
  reopenInput,
  raiseUnpaid,
  reopenRefusal,
} from './reopenModel';
import '@/modules/payroll/words/run';
import '@/modules/payroll/words/work';

/**
 * Reopens a LOCKED run (T-0244 S2) with a written reason. What happens, and what keeps a run locked, is said before
 * anything is sent. A run whose bank file was exported needs an explicit "I know"; the server may ask for it too (the
 * file can be exported in another tab), and then the same reason is sent again with the acknowledgement.
 */
export function ReopenRunDialog({
  run,
  onClose,
  onReopened,
  onRefused,
}: {
  run: PayrollRun;
  onClose: () => void;
  onReopened: (next: PayrollRun) => void;
  /** The run changed elsewhere (reopened, gone): the page reads it again. */
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const [reason, setReason] = useState('');
  const [reasonError, setReasonError] = useState<'required' | 'short' | 'long' | null>(null);
  /** Known from the run, or said by the server: the bank file of this version was exported. */
  const [bankAsked, setBankAsked] = useState(() => bankFileExported(run));
  const [serverAsked, setServerAsked] = useState(false);
  const [acknowledged, setAcknowledged] = useState(false);
  const [ackMissing, setAckMissing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<ReopenRefusal | null>(null);
  const [takeBack, setTakeBack] = useState(false);
  const bankRef = useRef<HTMLDivElement>(null);
  const refusalRef = useRef<HTMLDivElement>(null);
  const bankId = useId();

  // The submit button goes with the form (hideSubmit): its focus moves to the refusal message (u810-8, WCAG 2.4.3).
  useEffect(() => {
    if (refusal) refusalRef.current?.focus();
  }, [refusal]);

  async function submit(): Promise<boolean> {
    const problem = reasonProblem(reason);
    setReasonError(problem);
    const ackNeeded = bankAsked && !acknowledged;
    setAckMissing(ackNeeded);
    if (problem || ackNeeded) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.reopen(client, run.id, reopenInput(run, reason, bankAsked && acknowledged)));
    setSaving(false);
    if (outcome.ok) {
      onReopened(outcome.data);
      return false;
    }
    if (asksBankFile(outcome.failure)) {
      setBankAsked(true);
      setServerAsked(true);
      setAcknowledged(false);
      requestAnimationFrame(() => bankRef.current?.focus());
      return false;
    }
    if (reasonRefused(outcome.failure)) {
      setReasonError(reasonLength(reason) > REOPEN_REASON.max ? 'long' : 'short');
      return true;
    }
    const refused = reopenRefusal(outcome.failure);
    if (refused) {
      setRefusal(refused);
      setTakeBack(refused === 'corrections' && raiseUnpaid(outcome.failure));
    }
    else setFailure(outcome.failure);
    return false;
  }

  /** After a refusal the run on the page may be out of date: it is read again. */
  const close = refusal && refusal !== 'denied' ? onRefused : onClose;

  return (
    <FormDialog
      title={t('reopen.title', { month: monthLabel(run.month) })}
      description={t('reopen.about')}
      saving={saving}
      savingLabel={t('reopen.saving')}
      failure={failure}
      hasErrors={false}
      onClose={close}
      onSubmit={submit}
      submitLabel={t('reopen.confirm')}
      submitVariant="destructive"
      dismissLabel={refusal ? t('reopen.close') : t('reopen.keep')}
      hideSubmit={refusal !== null}
      stickyActions
    >
      {refusal ? (
        <div ref={refusalRef} tabIndex={-1} className={refusalClasses}>
          <InlineMessage tone="warning" role="alert">
            <p className="font-semibold">{t('reopen.refusedTitle')}</p>
            <p className="mt-1">{t(`reopen.refused.${refusal}`)}</p>
            {takeBack ? <p className="mt-2">{t('reopen.raiseUnpaid')}</p> : null}
            {CORRECT_INSTEAD.has(refusal) ? <p className="mt-2">{t('reopen.correctInstead')}</p> : null}
            {refusal === 'inTransfer' ? (
              <Link href={PAYROLL_PATHS.payments(run.id)} className="mt-2 inline-block underline underline-offset-4 max-md:py-3">
                {t('payments.open')}
              </Link>
            ) : null}
            {refusal === 'paidByHand' ? (
              <Link href={PAYROLL_PATHS.outsidePayments(run.id)} className="mt-2 inline-block underline underline-offset-4 max-md:py-3">
                {t('byHand.open')}
              </Link>
            ) : null}
          </InlineMessage>
        </div>
      ) : (
        <>
          <section aria-label={t('reopen.effects')} className="flex flex-col gap-3 text-sm">
            <dl className="flex flex-col gap-3 rounded-card border border-border bg-muted p-3">
              <div>
                <dt className="font-semibold">{t('reopen.whatHappens')}</dt>
                <dd>{t('reopen.backToCalculated')}</dd>
                <dd>{t('reopen.employeesHidden')}</dd>
                <dd>{t('reopen.laterRuns')}</dd>
                <dd>{t('reopen.versionKept')}</dd>
              </div>
              <div>
                <dt className="font-semibold">{t('reopen.whenNot')}</dt>
                <dd>{t('reopen.whenNotText')}</dd>
              </div>
            </dl>
          </section>
          {bankAsked ? (
            <div
              ref={bankRef}
              tabIndex={-1}
              role={serverAsked ? 'alert' : 'group'}
              aria-labelledby={bankId}
              className="flex flex-col gap-2 rounded-card outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
            >
              <InlineMessage tone="warning">
                <p id={bankId} className="font-semibold">
                  {t('reopen.bank.title')}
                </p>
                <p className="mt-1">
                  {run.wps_exported_at && !serverAsked
                    ? t('reopen.bank.exportedAt', { at: dates.instant(run.wps_exported_at) })
                    : t('reopen.bank.exported')}
                </p>
              </InlineMessage>
              <CheckboxField
                name="acknowledge_bank_file"
                label={t('reopen.bank.acknowledge')}
                checked={acknowledged}
                onChange={(next) => {
                  setAcknowledged(next);
                  setAckMissing(false);
                }}
              />
              {ackMissing ? (
                <InlineMessage tone="danger" role="alert">
                  {t('reopen.bank.tick')}
                </InlineMessage>
              ) : null}
            </div>
          ) : null}
          <ReasonField
            label={t('reopen.reason')}
            hint={`${t(bankAsked ? 'reopen.reasonHintBank' : 'reopen.reasonHint')} ${t('reopen.reasonCount', { n: reasonLength(reason), max: REOPEN_REASON.max })}`}
            error={reasonError ? t(`reopen.reasonError.${reasonError}`, { min: REOPEN_REASON.min, max: REOPEN_REASON.max }) : undefined}
            value={reason}
            maxLength={REOPEN_REASON.max}
            onChange={(next) => {
              setReason(next);
              setReasonError(null);
            }}
          />
        </>
      )}
    </FormDialog>
  );
}
