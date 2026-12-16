import { ArrowRightIcon, CircleAlertIcon, FileTextIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { mayListRoute } from '@/app/routePermissions';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, ErrorState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { approvalsApi } from './approvalsApi';
import { type AvailableType, type DryRun, asApiObject } from './approvalsTypes';
import { usePick } from './approvalsUi';
import { AnswersList } from './designer/AnswersSection';
import { RouteLine } from './designer/dryRunUi';
import {
  type AnswerErrors,
  type FormValues,
  initialValues,
  serverAnswerErrors,
  toAnswers,
} from './designer/formModel';
import { RequestFormFields } from './designer/RequestFormFields';
import { startOf, startScreen } from './ownScreen';
import { APPROVALS_PATHS, parseRequestRoute, parseSubject } from './paths';
import { useDirectory } from './pickers';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/**
 * `/requests/new/<code>` (spec 10 §6) — the form of one type, then one review screen (answers + who will
 * decide, from a dry run) before sending. A type the user may not submit (draft, audience) is "not available".
 * A built-in type has no form here: it starts from its module's screen (T-0188).
 */
export function RequestFormPage({ code }: { code: string }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const subject = parseSubject(useLocationSearch());
  const types = useApiLoad(() => approvalsApi.listAvailableTypes(client, subject), [client, subject]);
  const maySubmit = permissions.can(PERMISSION.approvalsSubmit) || permissions.can(PERMISSION.approvalsSubmitOnBehalf);

  if (!maySubmit) {
    return (
      <>
        <PageHeader title={t('rd.picker.title')} />
        <DeniedState />
      </>
    );
  }
  if (types.state.status === 'loading') return <LoadingState lines={6} />;
  if (types.state.status === 'failed') return <ApiFailureState failure={types.state.failure} onRetry={types.reload} />;
  const type = types.state.data.items.find((candidate) => candidate.code === code);
  if (!type) {
    return (
      <>
        <BackToPicker subject={subject} />
        <ErrorState code="NOT_FOUND" title={t('rd.audience.not_eligible')} description={t('rd.form.not_available_hint')} />
      </>
    );
  }
  if (type.module) return <StartsInModule type={type} subject={subject} />;
  return <RequestForm key={`${type.id}:${type.form_version ?? 0}`} type={type} subject={subject} onLimit={types.reload} />;
}

function BackToPicker({ subject }: { subject: string | null }) {
  const { t } = useApprovalsTranslation();
  return (
    <Link href={APPROVALS_PATHS.newRequest(subject)} className="mb-2 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('rd.form.back_to_types')}
    </Link>
  );
}

/**
 * A direct link to a built-in type: on to its own screen, with an employee chosen to the staff screen of
 * that employee. Without such a screen, or without the right to file for him, it says where it starts.
 */
function StartsInModule({ type, subject }: { type: AvailableType; subject: string | null }) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const permissions = usePermissions();
  const screen = startScreen(type, subject, permissions.can);
  useEffect(() => {
    // Only from this address: once it has changed, `subject` is gone and `screen` would be the user's own page.
    if (screen && parseRequestRoute(window.location.pathname)?.kind === 'form') navigate(screen, { replace: true });
  }, [screen]);
  if (screen) return <LoadingState lines={6} />;
  const start = startOf(type, subject);
  return (
    <>
      <BackToPicker subject={subject} />
      <PageHeader title={pick(type.name_ar, type.name_en)} />
      <EmptyState
        icon={FileTextIcon}
        title={t('rd.starts_in.title')}
        description={t(`rd.starts_in.${start.text}`)}
        action={
          start.href && mayListRoute(start.href, permissions.can) ? (
            <Button asChild>
              <Link href={start.href}>{t('rd.starts_in.open')}</Link>
            </Button>
          ) : null
        }
      />
    </>
  );
}

type Step = { kind: 'fill' } | { kind: 'review'; answers: Record<string, unknown>; route: DryRun | null };

function RequestForm({ type, subject, onLimit }: { type: AvailableType; subject: string | null; onLimit: () => void }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { roles } = useDirectory();
  const fields = type.fields.filter((field) => field.key);
  const [values, setValues] = useState<FormValues>(() => initialValues(fields));
  const [errors, setErrors] = useState<AnswerErrors>({});
  const [step, setStep] = useState<Step>({ kind: 'fill' });
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const name = pick(type.name_ar, type.name_en);
  const description = pick(type.description_ar ?? '', type.description_en ?? '');
  const limited = type.limit_reached;
  const hasErrors = Object.keys(errors).length > 0;

  function focusFirstError() {
    requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"], [aria-invalid="true"] input')?.focus());
  }

  async function review() {
    setFailure(null);
    setRefusal(null);
    const { answers, errors: found } = toAnswers(fields, values, today);
    setErrors(found);
    if (Object.keys(found).length > 0) {
      focusFirstError();
      return;
    }
    setBusy(true);
    const outcome = await callApi(() =>
      approvalsApi.dryRun(client, { request_type_id: type.id, subject_employee_id: subject, answers: asApiObject(answers) }),
    );
    setBusy(false);
    // The route is a help, not a gate: without it the employee can still send.
    if (outcome.ok && outcome.data.answer_errors.length > 0) {
      setErrors(serverAnswerErrors(outcome.data.answer_errors, 'answers', fields));
      focusFirstError();
      return;
    }
    setStep({ kind: 'review', answers, route: outcome.ok ? outcome.data : null });
    requestAnimationFrame(() => document.getElementById('rd-review-heading')?.focus());
  }

  async function send(answers: Record<string, unknown>) {
    setFailure(null);
    setRefusal(null);
    setBusy(true);
    const outcome = await callApi(() =>
      approvalsApi.submitRequest(client, {
        request_type_code: type.code,
        subject_ref: subject,
        answers: asApiObject(answers),
      }),
    );
    setBusy(false);
    if (outcome.ok) {
      navigate(APPROVALS_PATHS.request(outcome.data.id));
      return;
    }
    const codes = outcome.failure.details.map((detail) => detail.code);
    if (outcome.failure.kind === 'denied' || codes.includes('NOT_ELIGIBLE')) {
      setRefusal(t('rd.audience.not_eligible'));
      return;
    }
    if (codes.includes('STARTS_IN_MODULE')) {
      setRefusal(t('rd.starts_in.refused'));
      return;
    }
    if (codes.includes('LIMIT_REACHED')) {
      setRefusal(t('rd.limit.reached_open'));
      onLimit();
      return;
    }
    const fieldErrors = serverAnswerErrors(outcome.failure.details, 'answers', fields);
    if (Object.keys(fieldErrors).length > 0) {
      setErrors(fieldErrors);
      setStep({ kind: 'fill' });
      focusFirstError();
      return;
    }
    setFailure(outcome.failure);
  }

  const header = (
    <>
      <BackToPicker subject={subject} />
      <PageHeader title={name} subtitle={type.form_version ? t('rd.form.version', { n: type.form_version }) : undefined} />
      {description ? <p className="mb-4 max-w-2xl rounded-input bg-muted p-3 text-sm">{description}</p> : null}
      {limited ? (
        <InlineMessage tone="warning" role="alert" className="mb-4">
          {type.next_allowed_on ? t('rd.limit.reached', { date: dates.civil(type.next_allowed_on) }) : t('rd.limit.reached_open')}
        </InlineMessage>
      ) : null}
      {refusal ? (
        <InlineMessage tone="danger" role="alert" className="mb-4">
          {refusal}
        </InlineMessage>
      ) : null}
    </>
  );

  if (step.kind === 'review') {
    return (
      <>
        {header}
        <section aria-labelledby="rd-review-heading" className="flex max-w-2xl flex-col gap-4 rounded-card border border-border bg-card p-4 sm:p-6">
          <h2 id="rd-review-heading" tabIndex={-1} className="text-base font-semibold outline-none">
            {t('rd.form.review')}
          </h2>
          {fields.length > 0 ? <AnswersList fields={fields} answers={step.answers} values={values} /> : <p className="text-sm text-muted-foreground">{t('rd.form.no_answers')}</p>}
          {step.route ? (
            step.route.steps.length > 0 ? (
              <p className="text-sm">
                {t('rd.form.route_label')} <RouteLine steps={step.route.steps} roles={roles} />
              </p>
            ) : null
          ) : (
            <p className="flex items-center gap-1 text-sm text-muted-foreground">
              <CircleAlertIcon className="size-4" aria-hidden="true" />
              {t('rd.form.route_unknown')}
            </p>
          )}
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          <div className="sticky bottom-0 -mx-4 flex flex-wrap gap-2 border-t border-border bg-card px-4 py-3 sm:static sm:mx-0 sm:border-0 sm:p-0">
            <Button type="button" disabled={busy || limited} onClick={() => void send(step.answers)}>
              {busy ? t('rd.form.sending') : t('rd.form.send')}
            </Button>
            <Button type="button" variant="outline" disabled={busy} onClick={() => setStep({ kind: 'fill' })}>
              {t('rd.form.edit')}
            </Button>
          </div>
        </section>
      </>
    );
  }

  return (
    <>
      {header}
      <form
        ref={formRef}
        noValidate
        className="flex max-w-2xl flex-col gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          void review();
        }}
      >
        {hasErrors ? (
          <InlineMessage tone="danger" role="alert">
            {t('form.summary')}
          </InlineMessage>
        ) : failure ? (
          <SaveFailureMessage failure={failure} />
        ) : null}
        {fields.length === 0 ? <p className="text-sm text-muted-foreground">{t('rd.form.no_fields')}</p> : null}
        <RequestFormFields
          fields={fields}
          values={values}
          errors={errors}
          today={today}
          onChange={(key, value) => {
            setValues((prev) => ({ ...prev, [key]: value }));
            if (errors[key]) setErrors((prev) => Object.fromEntries(Object.entries(prev).filter(([k]) => k !== key)));
          }}
        />
        <div className="sticky bottom-0 -mx-4 flex flex-wrap gap-2 border-t border-border bg-background px-4 py-3 sm:static sm:mx-0 sm:border-0 sm:p-0">
          <Button type="submit" disabled={busy || limited}>
            {busy ? t('rd.form.checking') : t('rd.form.review_button')}
          </Button>
          <Button type="button" variant="outline" disabled={busy} onClick={() => navigate(APPROVALS_PATHS.newRequest(subject))}>
            {t('common.cancel')}
          </Button>
        </div>
      </form>
    </>
  );
}
