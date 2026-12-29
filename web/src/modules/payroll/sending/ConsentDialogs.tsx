import { type ReactNode, useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { entryRefusalOf } from '../entryMonth';
import { payrollApi } from '../payrollApi';
import type { PayrollRun, RunEntry, WaitingDifference } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** What the server says when the date cannot be recorded; null = a failure of another kind. */
export function consentRefusal(details: ApiFailure['details']): string | null {
  const has = (code: string) => details.some((detail) => detail.code === code);
  if (has('OWN_PAYSLIP')) return 'consent.own';
  if (has('CHANGED') || has('STALE_VERSION')) return 'consent.changed';
  return entryRefusalOf(details) === 'closed' ? 'consent.closed' : null;
}

/** One date for one amount: the day on the paper he signed. The system keeps the date, not the paper. */
function ConsentForm<T>({
  title,
  amount,
  about,
  save,
  onSaved,
  onRefused,
  onClose,
  denied,
}: {
  title: string;
  /** Halalas, above zero. */
  amount: number;
  about?: ReactNode;
  save: (date: string) => Promise<CallOutcome<T>>;
  onSaved: (answer: T) => void;
  /** The screen behind is out of date. */
  onRefused: () => void;
  onClose: () => void;
  /** The sentence for a 403: which rights this save needs (T-0244 S3). */
  denied: string;
}) {
  const { t } = usePayrollTranslation();
  const today = useTodayCivilDate();
  const [date, setDate] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit() {
    const problem = !date ? 'form.required' : date > today ? 'consent.future' : undefined;
    setError(problem);
    if (problem) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await save(date);
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const { details } = outcome.failure;
    if (details.some(({ code }) => code === 'IN_THE_FUTURE')) {
      setError('consent.future');
      return true;
    }
    const why = consentRefusal(details);
    setRefused(why);
    if (why) onRefused();
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog title={title} saving={saving} failure={failure} denied={denied} hasErrors={!!error} onClose={onClose} onSubmit={submit} submitLabel={t('consent.save')} hideSubmit={refused !== null}>
      {refused ? (
        <InlineMessage tone="danger" role="alert">
          {t(refused)}
        </InlineMessage>
      ) : (
        <>
          <p className="text-sm">
            {t('consent.amount')} <strong><Sar halalas={amount} unit /></strong>
          </p>
          {about}
          <Field label={t('consent.date')} hint={t('consent.dateHint')} required error={error ? t(error) : undefined}>
            {(control) => (
              <Input
                {...control}
                type="date"
                max={today}
                value={date}
                onChange={({ target }) => {
                  setDate(target.value);
                  setError(undefined);
                }}
              />
            )}
          </Field>
          <p className="text-sm text-muted-foreground">{t('consent.exact')}</p>
        </>
      )}
    </FormDialog>
  );
}

/** "Overpaid in an earlier month", typed without the date of his consent. */
export function EntryConsentDialog({
  run,
  entry,
  name,
  onClose,
  onSaved,
  onRefused,
}: {
  run: PayrollRun;
  entry: RunEntry;
  name: string;
  onClose: () => void;
  onSaved: (before: RunEntry, after: RunEntry) => void;
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  return (
    <ConsentForm
      title={t('consent.title', { name })}
      amount={entry.amount ?? 0}
      save={(consent_on) => callApi(() => payrollApi.updateEntry(client, run.id, entry.id, { consent_on, expected_version: entry.version ?? 0, reason: t('consent.reason') }))}
      onSaved={(after) => onSaved(entry, { ...after, file_count: after.file_count ?? entry.file_count })}
      onRefused={onRefused}
      onClose={onClose}
      denied={t('amountsRight.denied')}
    />
  );
}

/** An attendance difference against him: until the date is recorded it waits and nothing is taken. */
export function DifferenceConsentDialog({
  run,
  difference,
  name,
  onClose,
  onSaved,
  onRefused,
}: {
  run: PayrollRun;
  difference: WaitingDifference;
  name: string;
  onClose: () => void;
  onSaved: (run: PayrollRun) => void;
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const { employee, month, amount } = difference;
  return (
    <ConsentForm
      title={t('consent.title', { name })}
      amount={Math.abs(amount)}
      about={<p className="text-sm text-muted-foreground">{t('runAttendance.difference', { month: monthLabel(month) })}</p>}
      save={(consent_on) => callApi<PayrollRun>(() => payrollApi.differenceConsent(client, run.id, { employee_id: employee.id, month, amount, consent_on }))}
      onSaved={onSaved}
      onRefused={onRefused}
      onClose={onClose}
      denied={t('amountsRight.deniedBoth')}
    />
  );
}
