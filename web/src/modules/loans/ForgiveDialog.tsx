import { useRef, useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { randomId } from '@/lib/randomId';
import { useKeptInTab } from '@/lib/thisTab';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { DoubtNote, ReasonField, Refused } from './ChangeFields';
import { useHeldRuns } from './file/useHolders';
import { loansApi } from './loansApi';
import { beforeForgiving, checkReason, forgivingOf, heldSeqs } from './loansModel';
import { Money } from './loansUi';
import type { Loan, LoanForgiving } from './loanTypes';
import { type ForgiveAttempt, lookForForgiving } from './lostAnswer';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

/**
 * The company gives up what is left of a loan (T-0279 S4): always all of it that no sent run holds, and for good. What is forgiven
 * and what is still deducted stand here before it is done. Every try carries the same key until an answer comes, and what is not
 * known then outlives the dialog and the page, as of an early payment; the reason is not kept.
 */
export function ForgiveDialog({
  loan,
  requestWaits,
  onClose,
  onForgiven,
  onRefused,
}: {
  loan: Loan;
  /** An approved early payment of his waits to be recorded: the server forgives nothing beside it. */
  requestWaits: boolean;
  onClose: () => void;
  /** `changed`: it was forgiven before, with another reason than the one written now. `held`: what payroll runs held before it, also when that was in an earlier dialog. */
  onForgiven: (result: LoanForgiving, changed: boolean, held: readonly number[]) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const kept = useKeptInTab<ForgiveAttempt>(`loan-forgiving.${loan.id}`);
  const [open] = useState(kept.read);
  const attempt = useRef(open);
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, doubt, closing, save } = useLoanSave({ fields: ['reason'], onRefused, inDoubt: open !== null });
  const runs = useHeldRuns(loan, loan.schedule_version);
  const parts = forgivingOf(loan, runs.keeps);
  const looks = doubt === 'unknown';
  const nothing = parts.now + parts.unknown + parts.unread === 0;

  /** Kept while one of those sent may still be taken. */
  function remember(next: ForgiveAttempt) {
    attempt.current = next;
    if (next.sent.length > 0) kept.keep(next);
    else kept.drop();
  }

  async function look() {
    const looked = await lookForForgiving(client, loan.id, attempt.current!, reason.trim());
    remember(looked.attempt);
    return looked.seen;
  }

  const finish = (result: LoanForgiving, changed = false) => {
    const held = attempt.current?.held ?? heldSeqs(loan);
    kept.drop();
    onForgiven(result, changed, held);
  };

  function submit() {
    if (looks) return save(() => Promise.reject(new Error('nothing is sent in doubt')), finish, look);
    const wrong = checkReason(reason);
    if (wrong) {
      setErrors({ reason: wrong });
      return true;
    }
    return save(
      () => {
        // Before it is sent: the page may be left before the answer comes.
        const now = attempt.current ?? { key: randomId(), before: loan.forgiven ?? 0, held: heldSeqs(loan), sent: [] };
        remember({ ...now, sent: [...now.sent, loan.schedule_version] });
        return loansApi.forgive(client, loan.id, { reason: reason.trim(), schedule_version: loan.schedule_version, idempotency_key: now.key });
      },
      finish,
      look,
      () => remember({ ...attempt.current!, sent: attempt.current!.sent.slice(0, -1) }),
    );
  }

  const lines = [
    { key: 'outstanding', label: t('detail.outstanding'), amount: loan.outstanding },
    { key: 'kept', label: t('forgive.kept'), amount: parts.kept },
    { key: 'unknown', label: t('forgive.unknown'), amount: parts.unknown },
    { key: 'unread', label: t('forgive.unread'), amount: parts.unread },
  ].filter(({ key, amount }) => key === 'outstanding' || amount > 0);

  return (
    <FormDialog
      title={t('forgive.title')}
      description={t('forgive.hint')}
      saving={saving || (!looks && runs.reading)}
      failure={failure}
      hasErrors={Boolean(errors.reason)}
      onClose={closing(() => {
        if (doubt === 'taken') kept.drop();
        onClose();
      })}
      onSubmit={submit}
      submitLabel={t(looks ? 'lost.look' : 'forgive.confirm')}
      submitVariant={looks ? 'default' : 'destructive'}
      submitDisabled={!looks && (doubt === 'taken' || nothing || requestWaits)}
      dismissLabel={t('forgive.keep')}
    >
      <DoubtNote of={doubt} busy={saving} />
      {runs.reading ? (
        <p className="text-sm text-muted-foreground" role="status">
          {t('forgive.reading')}
        </p>
      ) : (
        <>
          <dl className="flex flex-col gap-1 text-sm">
            {lines.map(({ key, label, amount }) => (
              <div key={key} className="flex justify-between gap-4">
                <dt className="text-muted-foreground">{label}</dt>
                <dd className="font-medium">
                  <Money halalas={amount} unit />
                </dd>
              </div>
            ))}
            <div className="mt-1 flex justify-between gap-4 border-t border-border pt-2 text-base font-semibold">
              <dt>{t('forgive.now')}</dt>
              <dd>
                <Money halalas={parts.now} unit />
              </dd>
            </div>
          </dl>
          {parts.kept > 0 ? <InlineMessage tone="info">{t(nothing ? 'refused.NOTHING_TO_FORGIVE' : 'forgive.keptWhy')}</InlineMessage> : null}
          {parts.unknown > 0 ? <InlineMessage tone="info">{t('forgive.unknownWhy')}</InlineMessage> : null}
          {parts.unread > 0 ? (
            <InlineMessage tone="warning">
              {t('forgive.unreadWhy')}{' '}
              <button type="button" className="underline underline-offset-4" onClick={runs.reload}>
                {t('forgive.readAgain')}
              </button>
            </InlineMessage>
          ) : null}
          {parts.recalculate ? <InlineMessage tone="info">{t('forgive.recalculated')}</InlineMessage> : null}
        </>
      )}
      {requestWaits && refused !== 'refused.APPROVED_REQUEST_OPEN' ? <InlineMessage tone="warning">{t('refused.APPROVED_REQUEST_OPEN_FORGIVE')}</InlineMessage> : null}
      <ReasonField value={reason} error={errors.reason} required onChange={setReason} />
      {doubt === 'unknown' || doubt === 'notSaved' ? <InlineMessage tone="info">{t('forgive.firstCounts')}</InlineMessage> : null}
      <InlineMessage tone="warning">{t('forgive.forGood')}</InlineMessage>
      <Refused text={beforeForgiving(refused)} />
    </FormDialog>
  );
}
