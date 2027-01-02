import { type ReactNode, useState } from 'react';
import { noUnsentFiles } from '@/components/attachments';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { textareaClasses } from './CaseDialogs';
import { disciplineApi } from './disciplineApi';
import { NOTES_MAX } from './disciplineModel';
import type { ViolationReport, ViolationType } from './disciplineTypes';
import { REPORT_WINDOW_DAYS, type ReportErrors, type ReportFormValues, correctionRefusal, earliestReport, reportRefusal, sentOn, validateReport, validateReportUpdate } from './reportModel';
import { useDisciplineTranslation } from './useDisciplineTranslation';
import { FilesField, SeverityField, TimeField, TypeSelect, asksReason, filesError, filesRefusal, useDropForeignType, useHeldFiles, useTypesFor } from './ViolationFormParts';

/** The date, time and words of a report: also what may be corrected when it is returned. */
function FactFields({
  values,
  errors,
  onChange,
  reportedOn,
  rule,
  children,
}: {
  values: Pick<ReportFormValues, 'occurred_on' | 'occurred_time' | 'description'>;
  errors: ReportErrors;
  onChange: (key: 'occurred_on' | 'occurred_time' | 'description', value: string) => void;
  /** The day the report is made, or was: its 30 days count from it. */
  reportedOn: string;
  /** The rule that was reported, as far as it is known here: only a known one is said to do without words. */
  rule: ViolationType | undefined;
  children?: ReactNode;
}) {
  const { t } = useDisciplineTranslation();
  const err = (key: keyof ReportFormValues) => (errors[key] ? t(errors[key]!, { days: REPORT_WINDOW_DAYS }) : undefined);
  return (
    <>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t('record.occurredOn')} required error={err('occurred_on')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              name="occurred_on"
              min={earliestReport(reportedOn)}
              max={reportedOn}
              value={values.occurred_on}
              onChange={(event) => onChange('occurred_on', event.target.value)}
            />
          )}
        </Field>
        <TimeField value={values.occurred_time} error={err('occurred_time')} onChange={(value) => onChange('occurred_time', value)} />
        {children}
      </div>
      <Field label={t('report.description')} hint={t(asksReason(rule) || !rule ? 'report.descriptionHint' : 'report.descriptionHintOptional', { max: NOTES_MAX })} required={asksReason(rule)} error={err('description')}>
        {(control) => (
          <textarea
            {...control}
            name="description"
            rows={4}
            maxLength={NOTES_MAX}
            className={textareaClasses}
            value={values.description}
            onChange={(event) => onChange('description', event.target.value)}
          />
        )}
      </Field>
    </>
  );
}

/** A manager reports a violation (T-0299). Nothing is recorded and the employee is told nothing before it is approved. */
export function ReportDialog({ onClose, onCreated }: { onClose: () => void; onCreated: (report: ViolationReport) => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [values, setValues] = useState<ReportFormValues>({ employee_id: '', violation_code: '', occurred_on: today, occurred_time: '', severity: '', description: '' });
  const types = useTypesFor(values.employee_id);
  const rule = types.items.find((type) => type.code === values.violation_code);
  const files = useHeldFiles(noUnsentFiles);
  const [errors, setErrors] = useState<ReportErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const set = <K extends keyof ReportFormValues>(key: K, value: ReportFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  useDropForeignType(types, values.violation_code, () => set('violation_code', ''));

  async function submit() {
    const { errors: next, body } = validateReport(values, today, asksReason(rule));
    const wrongFiles = filesError(files.held, rule?.attachments_required === true);
    setErrors(next);
    files.setError(wrongFiles);
    if (!body || wrongFiles) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => disciplineApi.createReport(client, { ...body, ...(files.ids.length > 0 ? { attachment_file_ids: files.ids } : {}) }));
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    const refused = reportRefusal(outcome.failure);
    const refusedFiles = filesRefusal(outcome.failure);
    setErrors(refused);
    files.setError(refusedFiles);
    if (Object.keys(refused).length > 0 || refusedFiles) return true;
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('report.title')}
      description={t('report.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0 || !!files.error}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('report.submit')}
      wide
    >
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t('record.employee')} required error={errors.employee_id ? t(errors.employee_id) : undefined}>
          {(control) => (
            <EmployeeSelect control={control} employees={directory.list} value={values.employee_id} onChange={(id) => set('employee_id', id)} placeholder={t('record.pickEmployee')} />
          )}
        </Field>
        <Field
          label={t('record.type')}
          hint={types.state.status === 'failed' ? t('report.typesFailed') : undefined}
          required
          error={errors.violation_code ? t(errors.violation_code) : undefined}
        >
          {(control) => (
            <TypeSelect control={control} employeeId={values.employee_id} types={types} value={values.violation_code} onChange={(code) => set('violation_code', code)} />
          )}
        </Field>
      </div>
      <FactFields values={values} errors={errors} onChange={set} reportedOn={today} rule={rule}>
        <SeverityField value={values.severity} rule={rule} error={errors.severity ? t(errors.severity) : undefined} onChange={(value) => set('severity', value)} />
      </FactFields>
      <FilesField held={files.held} required={rule?.attachments_required === true} error={files.error ? t(files.error) : undefined} onChange={files.change} />
    </FormDialog>
  );
}

const COMMENT_MAX = 2000;

/** A returned report: corrected, saved and sent again in one go. Its files are changed on the page itself. */
export function CorrectReportDialog({ report, onClose, onSent }: { report: ViolationReport; onClose: () => void; onSent: () => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const reportedOn = sentOn(report);
  const [values, setValues] = useState({ occurred_on: report.occurred_on, occurred_time: report.occurred_time ?? '', description: report.description });
  const [comment, setComment] = useState('');
  const [errors, setErrors] = useState<ReportErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const types = useTypesFor(report.employee.id);
  // A rule that is not offered any more is not known here: the server then says whether it asks for words.
  const rule = types.items.find((type) => type.code === report.violation_code);
  const [savedOnly, setSavedOnly] = useState(false);

  async function submit() {
    const { errors: next, body } = validateReportUpdate(values, reportedOn, asksReason(rule));
    setErrors(next);
    if (!body || !report.approval_request_id) return true;
    setSaving(true);
    setFailure(null);
    setSavedOnly(false);
    const saved = await callApi(() => disciplineApi.updateReport(client, report.id, body));
    if (!saved.ok) {
      setSaving(false);
      const refused = correctionRefusal(saved.failure);
      setErrors(refused);
      if (Object.keys(refused).length > 0) return true;
      setFailure(saved.failure);
      return false;
    }
    const sent = await callApi(() => approvalsApi.resubmitRequest(client, report.approval_request_id!, { comment: comment.trim() || null }));
    setSaving(false);
    if (sent.ok) onSent();
    else {
      // The correction is kept; only the sending is to be tried again.
      setSavedOnly(true);
      setFailure(sent.failure);
    }
    return false;
  }

  return (
    <FormDialog
      title={t('report.correctTitle')}
      description={t('report.correctHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('report.sendAgain')}
      wide
    >
      {savedOnly ? (
        <InlineMessage tone="warning" role="alert">
          {t('report.savedNotSent')}
        </InlineMessage>
      ) : null}
      <FactFields values={values} errors={errors} onChange={(key, value) => setValues((current) => ({ ...current, [key]: value }))} reportedOn={reportedOn} rule={rule} />
      <Field label={t('report.comment')} hint={t('report.commentHint')}>
        {(control) => <textarea {...control} name="comment" rows={2} maxLength={COMMENT_MAX} className={textareaClasses} value={comment} onChange={(event) => setComment(event.target.value)} />}
      </Field>
    </FormDialog>
  );
}
