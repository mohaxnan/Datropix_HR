import { useEffect, useState } from 'react';
import { noUnsentFiles } from '@/components/attachments';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { disciplineApi } from './disciplineApi';
import {
  DISCOVERY_WINDOW_DAYS,
  type Errors,
  NOTES_MAX,
  SERVER_CODE,
  type ViolationFormValues,
  canPreview,
  discoveredTooLate,
  earliestDiscovery,
  takesMoney,
  validateViolation,
} from './disciplineModel';
import type { PenaltyProposal, Violation } from './disciplineTypes';
import { Money, WarningsList, useOccurrenceLabel, usePenaltyLabel } from './disciplineUi';
import { FilesField, SeverityField, TimeField, TypeSelect, asksReason, filesError, filesRefusal, useDropForeignType, useHeldFiles, useTypesFor } from './ViolationFormParts';
import { useDisciplineTranslation } from './useDisciplineTranslation';

const SERVER_FIELD: Record<string, keyof ViolationFormValues> = {
  employee_id: 'employee_id',
  violation_code: 'violation_code',
  occurred_on: 'occurred_on',
  discovered_on: 'discovered_on',
  occurred_time: 'occurred_time',
  severity: 'severity',
  investigation_notes: 'investigation_notes',
};

/**
 * The company's statement window (T-0142 D3, setting `discipline.statement_window_days`, default 5). The
 * setting is not readable from this screen yet (spec 09 §6.4 → T-0146), so the notice names the default and
 * the case page shows the real `statement_due_on` right after saving.
 */
const STATEMENT_WINDOW_DEFAULT_DAYS = 5;

/** The later of two `YYYY-MM-DD` dates (an empty one is ignored). */
const laterOf = (a: string, b: string) => (a && a > b ? a : b);

/**
 * Record a violation (HR): employee, violation type, date, investigation notes. While it is typed,
 * the table's proposed penalty is shown (how many earlier ones still count, amount from the basic salary,
 * warnings). Saving records it and sends the penalty for approval in one step.
 */
export function RecordViolationDialog({
  employeeId,
  onClose,
  onCreated,
}: {
  employeeId?: string;
  onClose: () => void;
  onCreated: (violation: Violation) => void;
}) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [values, setValues] = useState<ViolationFormValues>({
    employee_id: employeeId ?? '',
    violation_code: '',
    occurred_on: today,
    discovered_on: '',
    occurred_time: '',
    severity: '',
    investigation_notes: '',
    share: false,
  });
  const types = useTypesFor(values.employee_id);
  const rule = types.items.find((type) => type.code === values.violation_code);
  const files = useHeldFiles(noUnsentFiles);
  const [errors, setErrors] = useState<Errors<keyof ViolationFormValues>>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [confirming, setConfirming] = useState(false);
  const set = <K extends keyof ViolationFormValues>(key: K, value: ViolationFormValues[K]) => {
    setConfirming(false);
    setValues((current) => ({ ...current, [key]: value }));
  };
  const err = (key: keyof ViolationFormValues) => (errors[key] ? t(errors[key]!, { days: DISCOVERY_WINDOW_DAYS }) : undefined);

  useDropForeignType(types, values.violation_code, () => set('violation_code', ''));

  /**
   * The discovery date is checked as soon as it is typed (Art. 69: more than 30 days ago is refused by
   * the server), so HR sees why before pressing save. Other fields keep their errors.
   */
  function checkDiscovered(value: string) {
    setErrors((current) => {
      const next = { ...current };
      if (discoveredTooLate(value, today)) next.discovered_on = 'record.error.discoveredTooLate';
      else if (current.discovered_on === 'record.error.discoveredTooLate') delete next.discovered_on;
      return next;
    });
  }
  function changeDiscovered(value: string) {
    set('discovered_on', value);
    checkDiscovered(value);
  }

  async function submit() {
    const { errors: next, body } = validateViolation(values, today, asksReason(rule));
    setErrors(next);
    const wrongFiles = filesError(files.held, rule?.attachments_required === true);
    files.setError(wrongFiles);
    if (!body || wrongFiles) {
      setConfirming(false);
      return true;
    }
    // Spec 09 §2: the facts are frozen once saved → a second, explicit press.
    if (!confirming) {
      setConfirming(true);
      return false;
    }
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => disciplineApi.record(client, { ...body, ...(files.ids.length > 0 ? { attachment_file_ids: files.ids } : {}) }));
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    const fields: Errors<keyof ViolationFormValues> = {};
    for (const detail of outcome.failure.details) {
      const key = SERVER_FIELD[detail.field];
      if (key) fields[key] = SERVER_CODE[detail.code] ?? 'form.invalid';
    }
    // INACTIVE of the rule is not INACTIVE of the person.
    if (outcome.failure.details.some(({ field, code }) => field === 'violation_code' && code === 'INACTIVE')) fields.violation_code = 'record.error.typeInactive';
    if (outcome.failure.details.some(({ field, code }) => field === 'severity' && code === 'INACTIVE')) fields.severity = 'severities.inactive';
    const refusedFiles = filesRefusal(outcome.failure);
    files.setError(refusedFiles);
    if (Object.keys(fields).length > 0 || refusedFiles) {
      setConfirming(false);
      setErrors(fields);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('record.title')}
      description={t('record.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0 || !!files.error}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={confirming ? t('record.confirmSubmit') : t('record.submit')}
      wide
    >
      <InlineMessage tone="info">{t('record.notice', { days: STATEMENT_WINDOW_DEFAULT_DAYS })}</InlineMessage>
      <div className="grid gap-4 sm:grid-cols-2">
        {employeeId ? null : (
          <Field label={t('record.employee')} required error={err('employee_id')}>
            {(control) => (
              <EmployeeSelect
                control={control}
                employees={directory.list}
                value={values.employee_id}
                onChange={(id) => set('employee_id', id)}
                placeholder={t('record.pickEmployee')}
              />
            )}
          </Field>
        )}
        <Field
          label={t('record.type')}
          hint={types.state.status === 'failed' ? t('record.typesFailed') : undefined}
          required
          error={err('violation_code')}
        >
          {(control) => (
            <TypeSelect control={control} employeeId={values.employee_id} types={types} value={values.violation_code} onChange={(code) => set('violation_code', code)} />
          )}
        </Field>
        <Field label={t('record.occurredOn')} required error={err('occurred_on')}>
          {(control) => (
            <Input {...control} type="date" name="occurred_on" max={today} value={values.occurred_on} onChange={(event) => set('occurred_on', event.target.value)} />
          )}
        </Field>
        <Field label={t('record.discoveredOn')} hint={t('record.discoveredHint')} error={err('discovered_on')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              name="discovered_on"
              min={laterOf(values.occurred_on, earliestDiscovery(today))}
              max={today}
              value={values.discovered_on}
              onChange={(event) => changeDiscovered(event.target.value)}
              onBlur={() => checkDiscovered(values.discovered_on)}
            />
          )}
        </Field>
        <TimeField value={values.occurred_time} error={err('occurred_time')} onChange={(value) => set('occurred_time', value)} />
        <SeverityField value={values.severity} rule={rule} error={err('severity')} onChange={(value) => set('severity', value)} />
      </div>
      <Field label={t('record.notes')} hint={t(asksReason(rule) || !rule ? 'record.notesHint' : 'record.notesHintOptional', { max: NOTES_MAX })} required={asksReason(rule)} error={err('investigation_notes')}>
        {(control) => (
          <textarea
            {...control}
            name="investigation_notes"
            rows={4}
            maxLength={NOTES_MAX}
            className="min-h-24 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
            value={values.investigation_notes}
            onChange={(event) => set('investigation_notes', event.target.value)}
          />
        )}
      </Field>
      <FilesField held={files.held} required={rule?.attachments_required === true} error={files.error ? t(files.error) : undefined} onChange={files.change} />
      <div>
        <CheckboxField name="share" label={t('record.share')} checked={values.share} onChange={(checked) => set('share', checked)} />
        <p className="text-xs text-muted-foreground">{t('record.shareHint')}</p>
      </div>
      <ProposalPreview values={values} today={today} />
      {confirming ? (
        <InlineMessage tone="warning" role="alert">
          {t('record.confirm')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

/** The table's proposal for the current inputs (asked again whenever employee, type or date change). */
function ProposalPreview({ values, today }: { values: ViolationFormValues; today: string }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const penaltyLabel = usePenaltyLabel();
  const occurrenceLabel = useOccurrenceLabel();
  const ready = canPreview(values, today);
  const { employee_id: employeeId, violation_code: code, occurred_on: occurredOn } = values;
  const [outcome, setOutcome] = useState<{ key: string; result: CallOutcome<PenaltyProposal> } | null>(null);
  const key = `${employeeId}|${code}|${occurredOn}`;

  useEffect(() => {
    if (!ready) return;
    let active = true;
    void callApi(() => disciplineApi.preview(client, { employee_id: employeeId, violation_code: code, occurred_on: occurredOn })).then((result) => {
      if (active) setOutcome({ key, result });
    });
    return () => {
      active = false;
    };
  }, [client, ready, employeeId, code, occurredOn, key]);

  const current = outcome?.key === key ? outcome.result : null;
  let body;
  if (!ready) body = <p className="text-muted-foreground">{t('record.previewEmpty')}</p>;
  else if (!current) body = <p className="text-muted-foreground">{t('record.previewLoading')}</p>;
  else if (!current.ok) body = <p className="text-muted-foreground">{t('record.previewFailed')}</p>;
  else {
    const proposal = current.data;
    body = (
      <div className="flex flex-col gap-2">
        <p className="font-semibold">
          {t('record.proposed')} {penaltyLabel(proposal.penalty)}
        </p>
        <p>
          {occurrenceLabel(proposal.prior_count + 1)}
          {' — '}
          {proposal.prior_count === 0 ? t('record.noPrior') : t('record.prior', { count: proposal.prior_count })}
        </p>
        {takesMoney(proposal.penalty.kind) ? (
          <p>
            {t('record.amount')} <Money halalas={proposal.deduction_amount} unit />{' '}
            <span className="text-muted-foreground">
              ({t('record.dailyWage')} <Money halalas={proposal.daily_wage} unit />)
            </span>
          </p>
        ) : null}
        <WarningsList warnings={proposal.warnings} />
      </div>
    );
  }
  return (
    <section aria-label={t('record.previewTitle')} aria-live="polite" className="rounded-card bg-muted p-3 text-sm">
      <h3 className="mb-1 text-xs font-medium text-muted-foreground">{t('record.previewTitle')}</h3>
      {body}
    </section>
  );
}
