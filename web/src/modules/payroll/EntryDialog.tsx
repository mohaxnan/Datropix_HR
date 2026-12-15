import { type ReactNode, useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { EmployeeSelect, useMonthLabel } from '@/modules/time/timeUi';
import { type EntryRefusal, entryRefusalOf, hasSameEntry } from './entryMonth';
import { callDelete, payrollApi } from './payrollApi';
import {
  EMPTY_ENTRY,
  ENTRY_TYPES,
  type EntryErrors,
  type EntryValues,
  formatHours,
  formatSar,
  isOtherEntryCode,
  parseOvertime,
  parseSar,
  serverErrors,
  validateEntry,
} from './payrollModel';
import { ENTRY_KINDS, type EntryKind, type PayrollRun, type RunEntry } from './payrollTypes';
import { useLineLabel } from './payrollUi';
import { useClearedErrors } from './useClearedErrors';
import { usePayrollTranslation } from './usePayrollTranslation';

type Employees = Parameters<typeof EmployeeSelect>[0]['employees'];

/**
 * Add one addition / deduction / overtime to a run. Used on the run page (any employee of the run)
 * and in the employee's file (`EmployeeEntryDialog`: fixed employee, chosen month). What was typed
 * stays after any refusal.
 */
export function EntryDialog({
  run,
  employees,
  employeeId,
  existing,
  initialKind,
  title,
  description,
  submitLabel,
  monthField,
  onMissingRun,
  onRefused,
  onClose,
  onSaved,
}: {
  /** The month the entry goes to; null while none is chosen (employee's file only). */
  run: PayrollRun | null;
  /** The employees to choose from; leave out with `employeeId`. */
  employees?: Employees;
  employeeId?: string;
  /** Entries already in this run, for the "same item twice" warning. */
  existing: readonly RunEntry[];
  initialKind?: EntryKind;
  title: (kind: EntryKind) => string;
  description?: ReactNode;
  submitLabel?: (kind: EntryKind) => string;
  /** Shown first in the form; gets the reason when the server refused this month. */
  monthField?: (refusal: EntryRefusal | null) => ReactNode;
  onMissingRun?: () => void;
  onRefused?: (refusal: EntryRefusal) => void;
  onClose: () => void;
  onSaved: (entry: RunEntry, run: PayrollRun) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const lineLabel = useLineLabel();
  const [values, setValues] = useState<EntryValues>({
    ...EMPTY_ENTRY,
    employee_id: employeeId ?? '',
    kind: initialKind ?? EMPTY_ENTRY.kind,
  });
  const [errors, setErrors] = useState<EntryErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<{ reason: EntryRefusal; runId: string } | null>(null);
  const set = <K extends keyof EntryValues>(key: K, value: EntryValues[K]) => setValues((prev) => ({ ...prev, [key]: value }));
  // Another kind has other fields (`name` comes with T-0180); only "other" needs the note.
  useClearedErrors(values, setErrors, { kind: ['code', 'name', 'amount', 'hours', 'note'], code: ['note'] });
  // "Not paid in this month" is about one month only: choosing another month clears it.
  const notInRun = refusal?.reason === 'notInRun' && refusal.runId === run?.id;

  async function submit() {
    const checked = validateEntry(values);
    setErrors(checked.errors);
    if (!checked.body) return true;
    if (!run) {
      onMissingRun?.();
      return false;
    }
    setSaving(true);
    setFailure(null);
    setRefusal(null);
    const outcome = await callApi(() => payrollApi.addEntry(client, run.id, checked.body!));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data, run);
      return false;
    }
    const refused = entryRefusalOf(outcome.failure.details);
    if (refused) {
      setRefusal({ reason: refused, runId: run.id });
      onRefused?.(refused);
      return refused === 'notInRun';
    }
    const { overtime_minutes: minutes, ...fields } = serverErrors(outcome.failure.details);
    const shown: EntryErrors = { ...fields, ...(minutes ? { hours: 'entries.error.hours' } : {}) };
    if (Object.keys(shown).length > 0) {
      setErrors(shown);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const overtime = values.kind === 'OVERTIME';
  const other = !overtime && isOtherEntryCode(values.code);
  const types: readonly string[] = values.kind === 'OVERTIME' ? [] : ENTRY_TYPES[values.kind];
  const amount = parseSar(values.amount);
  const minutes = parseOvertime(values.hours);
  const month = run ? monthLabel(run.month) : '';
  let preview: string | null = null;
  if (run && overtime && minutes !== null) preview = t('pre.overtime', { hours: formatHours(minutes), month });
  else if (run && !overtime && values.code && amount !== null) {
    preview = t(values.kind === 'DEDUCTION' ? 'pre.deduction' : 'pre.addition', { amount: formatSar(amount), month, type: lineLabel(values.code) });
  }
  const duplicate =
    !!preview &&
    hasSameEntry(existing, {
      employee_id: values.employee_id,
      kind: values.kind,
      code: overtime ? null : values.code,
      amount: overtime ? null : amount,
      overtime_minutes: overtime ? minutes : null,
    });

  return (
    <FormDialog
      title={title(values.kind)}
      description={description}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={submitLabel?.(values.kind)}
      stickyActions
    >
      {refusal?.reason === 'closed' ? (
        <InlineMessage tone="danger" role="alert">
          {t(monthField ? 'err.closed' : 'err.closedRun')}
        </InlineMessage>
      ) : null}
      {monthField?.(notInRun ? 'notInRun' : null)}
      {employees ? (
        <Field
          label={t('col.employee')}
          required
          error={errors.employee_id ? t(errors.employee_id) : notInRun ? t('err.notInRun', { month }) : undefined}
        >
          {(control) => (
            <EmployeeSelect
              control={control}
              employees={employees}
              value={values.employee_id}
              onChange={(id) => {
                set('employee_id', id);
                setRefusal(null);
              }}
              placeholder={t('entries.pickEmployee')}
            />
          )}
        </Field>
      ) : null}
      <Field label={t('entries.kindLabel')} required>
        {(control) => (
          <Select
            {...control}
            value={values.kind}
            // Another kind has other types: the chosen type is cleared.
            onChange={(event) => setValues((prev) => ({ ...prev, kind: event.target.value as EntryKind, code: '' }))}
          >
            {ENTRY_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {t(`kind.${kind}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {!overtime ? (
        <Field label={t('entries.typeLabel')} required error={errors.code ? t(errors.code) : undefined}>
          {(control) => (
            <Select {...control} value={values.code} onChange={(event) => set('code', event.target.value)}>
              <option value="">{t('entries.pickType')}</option>
              {types.map((code) => (
                <option key={code} value={code}>
                  {lineLabel(code)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      {overtime ? (
        <Field label={t('entries.hoursLabel')} hint={t('entries.hoursHint')} required error={errors.hours ? t(errors.hours) : undefined}>
          {(control) => <Input {...control} inputMode="numeric" dir="ltr" value={values.hours} onChange={(event) => set('hours', event.target.value)} />}
        </Field>
      ) : (
        <Field label={t('entries.amountLabel')} hint={t('entries.amountHint')} required error={errors.amount ? t(errors.amount) : undefined}>
          {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set('amount', event.target.value)} />}
        </Field>
      )}
      <Field
        label={t('col.note')}
        hint={other ? t('entries.noteOtherHint') : t('entries.noteHint')}
        required={other}
        error={errors.note ? t(errors.note) : undefined}
      >
        {(control) => <Input {...control} value={values.note} onChange={(event) => set('note', event.target.value)} />}
      </Field>
      {/* Always mounted, so a screen reader announces the sentence when it appears or changes. */}
      <div role="status" aria-live="polite" className="flex flex-col gap-2">
        {preview ? (
          <InlineMessage tone="info">
            <p className="font-semibold">{t('add.before')}</p>
            <p>{preview}</p>
          </InlineMessage>
        ) : null}
        {duplicate ? <InlineMessage tone="warning">{t('pre.dup')}</InlineMessage> : null}
      </div>
    </FormDialog>
  );
}

/** Confirms, then deletes one entry of an open run (the run page and the employee's file). */
export function DeleteEntryDialog({
  entry,
  month,
  onClose,
  onDeleted,
  onRefused,
}: {
  entry: RunEntry;
  /** `YYYY-MM` of the run. */
  month: string;
  onClose: () => void;
  onDeleted: () => void;
  /** The run closed meanwhile: the screen behind reads it again. */
  onRefused?: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const lineLabel = useLineLabel();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const closed = !!failure && entryRefusalOf(failure.details) === 'closed';

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callDelete(() => payrollApi.deleteEntry(client, entry.run_id, entry.id));
    setSaving(false);
    // Already gone (another tab) = the wanted result.
    if (outcome.ok || outcome.failure.code === 'NOT_FOUND') {
      onDeleted();
      return false;
    }
    setFailure(outcome.failure);
    if (entryRefusalOf(outcome.failure.details) === 'closed') onRefused?.();
    return false;
  }

  return (
    <FormDialog
      title={t('del.title', { type: lineLabel(entry.code), month: monthLabel(month) })}
      description={t('del.text')}
      saving={saving}
      failure={closed ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('entries.remove')}
      submitVariant="destructive"
    >
      {closed ? (
        <InlineMessage tone="danger" role="alert">
          {t('err.deleteClosed')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
