import { BotIcon, CircleAlertIcon, CircleCheckIcon, CircleXIcon } from 'lucide-react';
import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { approvalsApi } from '../approvalsApi';
import { type DryRun, type DryRunStep, asApiObject } from '../approvalsTypes';
import { Badge, useChainName, usePersonLabel, usePick } from '../approvalsUi';
import { useDirectory } from '../pickers';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { fallbackKey, fallbackTone, useDryRunStepLabel } from './dryRunUi';
import { type AnswerErrors, type FormValues, initialValues, serverAnswerErrors, toAnswers } from './formModel';
import { RequestFormFields } from './RequestFormFields';
import type { DesignerContext } from './RequestTypeDesigner';

/**
 * Tab «تجربة» (spec 10 §3.6): pick an employee, fill the SAVED draft form, see whether he may submit, which
 * path matches and who would decide each step, with warnings (missing manager, inactive person). Writes nothing.
 */
export function TestTab({ context }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const person = usePersonLabel();
  const chainName = useChainName();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { roles } = useDirectory();
  const stepLabel = useDryRunStepLabel(roles);
  const employees = useVisibleEmployees({ activeOnly: true });
  const { type, form } = context;
  const fields = (form?.fields ?? []).filter((field) => field.key);
  const [subject, setSubject] = useState('');
  const [values, setValues] = useState<FormValues>(() => initialValues(fields));
  const [errors, setErrors] = useState<AnswerErrors>({});
  const [running, setRunning] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [result, setResult] = useState<DryRun | null>(null);
  const merged = { ...initialValues(fields), ...values };

  async function run() {
    setFailure(null);
    // Missing answers are fine here: the server lists what a real submit would refuse.
    const { answers } = toAnswers(fields, merged, today);
    setRunning(true);
    const outcome = await callApi(() =>
      approvalsApi.dryRun(client, {
        request_type_id: type.id,
        subject_employee_id: subject || null,
        answers: asApiObject(answers),
        use_draft: true,
      }),
    );
    setRunning(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      setResult(null);
      return;
    }
    // The test sends no file, so a missing one is no finding.
    const fileFields = new Set(fields.filter((field) => field.field_type === 'ATTACHMENT').map((field) => `answers.${field.key}`));
    const answer_errors = outcome.data.answer_errors.filter((error) => !fileFields.has(error.field));
    setResult({ ...outcome.data, answer_errors });
    setErrors(serverAnswerErrors(answer_errors));
  }

  return (
    <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
      <section aria-labelledby="rd-test-input" className="flex flex-col gap-4">
        <h2 id="rd-test-input" className="text-base font-semibold">
          {t('rd.test.title')}
        </h2>
        <p className="text-sm text-muted-foreground">{t('rd.test.note')}</p>
        <Field label={t('rd.test.employee')}>
          {(control) => (
            <Select {...control} name="test_subject" value={subject} onChange={(e) => setSubject(e.target.value)}>
              <option value="">{t('rd.test.myself')}</option>
              {(employees.state.status === 'ready' ? employees.state.data.items : []).map((employee) => (
                <option key={employee.id} value={employee.id}>
                  {person(employee)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {fields.length === 0 ? <p className="text-sm text-muted-foreground">{t('rd.test.no_fields')}</p> : null}
        <RequestFormFields
          fields={fields}
          values={merged}
          errors={errors}
          today={today}
          idPrefix="test"
          sampleFiles
          onChange={(key, value) => setValues((prev) => ({ ...prev, [key]: value }))}
        />
        <Button type="button" className="self-start" disabled={running} onClick={() => void run()}>
          {running ? t('rd.test.running') : t('rd.test.run')}
        </Button>
      </section>
      <section aria-labelledby="rd-test-result" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
        <h2 id="rd-test-result" className="text-base font-semibold">
          {t('rd.test.result')}
        </h2>
        <div role="status" aria-live="polite" className="flex flex-col gap-3">
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          {!result && !failure ? <p className="text-sm text-muted-foreground">{t('rd.test.empty')}</p> : null}
          {result ? (
            <>
              {result.eligible ? (
                <Badge tone="success" icon={CircleCheckIcon}>
                  {t('rd.test.eligible')}
                </Badge>
              ) : (
                <Badge tone="danger" icon={CircleXIcon}>
                  {t('rd.test.not_eligible')}
                </Badge>
              )}
              {result.limit_reached ? (
                <InlineMessage tone="warning">
                  {result.next_allowed_on ? t('rd.limit.reached', { date: dates.civil(result.next_allowed_on) }) : t('rd.limit.reached_open')}
                </InlineMessage>
              ) : null}
              {result.answer_errors.length > 0 ? <InlineMessage tone="warning">{t('rd.test.answer_errors', { count: result.answer_errors.length })}</InlineMessage> : null}
              <p className="text-sm">
                {t('rd.test.path')}: <span className="font-medium">{result.chain_name ? chainName(result.chain_name) : t('rd.test.fallback_path')}</span>
              </p>
              <ol className="flex flex-col gap-2">
                {result.steps.map((step, index) => (
                  <li key={index} className="flex flex-col gap-1 text-sm">
                    <span>
                      {t('detail.stepLabel', { n: index + 1 })} — <bdi>{stepLabel(step)}</bdi>
                    </span>
                    {step.fallback_reason ? <StepReason step={step} /> : null}
                  </li>
                ))}
              </ol>
            </>
          ) : null}
        </div>
        <p className="text-xs text-muted-foreground">{t('rd.test.writes_nothing', { name: pick(type.name_ar, type.name_en) })}</p>
      </section>
    </div>
  );
}

const REASON_CLASSES = { success: 'text-success-fg', danger: 'text-danger-fg', warning: 'text-warning-fg' } as const;

/** Why a step has no approver of its own, or how the system decides it (T-0236: auto_approved / auto_rejected / auto_held). */
function StepReason({ step }: { step: DryRunStep }) {
  const { t } = useApprovalsTranslation();
  const key = fallbackKey(step);
  const Icon = key === 'auto_approved' || key === 'auto_rejected' ? BotIcon : CircleAlertIcon;
  return (
    <span className={`inline-flex items-center gap-1 text-xs ${REASON_CLASSES[fallbackTone(key)]}`}>
      <Icon className="size-3.5 shrink-0" aria-hidden="true" />
      {t(`rd.test.fallback.${key}`)}
    </span>
  );
}
