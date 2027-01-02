import { CheckIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { peopleApi } from '@/modules/people/peopleApi';
import type { Employee } from '@/modules/people/peopleTypes';
import { exitPlansApi } from '@/modules/tasks/exitPlans/planModel';
import { useTasksTranslation } from '@/modules/tasks/useTasksTranslation';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { exitApi } from './exitApi';
import { DetailFields, NoticeLine, PersonSelect, TypeFields } from './ExitFields';
import { EMPTY_EXIT, type ExitCaseInput, type ExitErrors, type ExitReason, type ExitValues, TYPE_FIELDS, changed, detailErrors, hasCode, isOpen, isSameCase, serverErrors, toInput, typeErrors } from './exitModel';
import { Fact, FactCard } from './exitUi';
import { LeaveDialog } from './LeaveDialog';

const FORM_ID = 'new-exit-case';
const STEPS = ['type', 'details', 'review'] as const;
type Step = (typeof STEPS)[number];
/** A double click is over after this (ms). */
const STEP_PAUSE = 500;

/** `/eos/exits/new[?employee=<id>]`: the reason, the details, a last look. It saves a draft; confirming is a step of its own on the case. */
export function NewExitCasePage({ employeeId }: { employeeId: string | null }) {
  const { t } = useEosTranslation();
  const mayManage = usePermissions().can(PERMISSION.eosExitManage);
  const me = useMyEmployee();
  const mine = me.state.status === 'ready' ? me.state.data.employee_id : null;
  if (!mayManage) return <DeniedState description={t('exit.form.denied')} />;
  if (me.state.status === 'loading') return <LoadingState lines={6} />;
  if (employeeId && employeeId === mine) return <DeniedState title={t('exit.form.ownTitle')} description={t('exit.form.own')} />;
  return employeeId ? <ForEmployee id={employeeId} mine={mine} /> : <ExitForm person={null} mine={mine} />;
}

const NONE: ClientResult<null> = { data: null, response: new Response() };

function ForEmployee({ id, mine }: { id: string; mine: string | null }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const mayRead = usePermissions().can(PERMISSION.eosExitRead);
  const person = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  // One open case for each employee: said before anything is typed. Not known, the server says it on saving.
  const open = useApiLoad(() => (mayRead ? exitApi.openOf(client, id) : Promise.resolve(NONE)), [client, id, mayRead]);
  if (person.state.status === 'loading' || open.state.status === 'loading') return <LoadingState lines={6} />;
  if (person.state.status === 'failed') return <ApiFailureState failure={person.state.failure} onRetry={person.reload} />;
  const found = open.state.status === 'ready' ? open.state.data : null;
  const back = { href: PEOPLE_PATHS.employee(id), label: t('exit.form.backToFile') };
  if (found) {
    return (
      <EmptyState
        title={t(isOpen(found.status) ? 'exit.form.openTitle' : 'exit.form.leftTitle')}
        description={t(isOpen(found.status) ? 'exit.form.openText' : 'exit.form.leftText')}
        action={
          <Button asChild>
            <Link href={EOS_PATHS.exitCase(found.id)}>{t(isOpen(found.status) ? 'exit.form.openCase' : 'exit.form.leftCase')}</Link>
          </Button>
        }
      />
    );
  }
  if (person.state.data.status !== 'ACTIVE') {
    return (
      <EmptyState
        title={t('exit.form.endedTitle')}
        description={t('exit.form.ended')}
        action={
          <Button asChild variant="outline">
            <Link href={back.href}>{back.label}</Link>
          </Button>
        }
      />
    );
  }
  return <ExitForm person={person.state.data} mine={mine} />;
}

/** What is known after saving did not go through. `exists`: he has an open case that is not what was sent; `gone`: he left with a completed one; `maybeOurs`: he has one, and it cannot be read. */
type Trouble = { kind: 'unknown' | 'notSaved' | 'maybeOurs' | 'employee' } | { kind: 'exists' | 'gone'; id: string | null } | { kind: 'own' } | { kind: 'failed'; failure: ApiFailure };

function ExitForm({ person, mine }: { person: Employee | null; mine: string | null }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const pick = usePick();
  const mayRead = usePermissions().can(PERMISSION.eosExitRead);
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [values, setValues] = useState<ExitValues>({ ...EMPTY_EXIT, employee_id: person?.id ?? '' });
  const [errors, setErrors] = useState<ExitErrors>({});
  const [step, setStep] = useState<Step>('type');
  const [saving, setSaving] = useState(false);
  const [trouble, setTrouble] = useState<Trouble | null>(null);
  /** Saved by somebody who may not read exit cases: there is no page to go to. */
  const [savedUnread, setSavedUnread] = useState(false);
  const [tried, setTried] = useState(0);
  /** An earlier try may have been stored: a case like it is then ours. */
  const maybeStored = useRef(false);
  const openedAt = useRef(-STEP_PAUSE);
  const formRef = useRef<HTMLFormElement>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const home = person ? PEOPLE_PATHS.employee(person.id) : mayRead ? EOS_PATHS.exits : EOS_PATHS.list;
  const dirty = !savedUnread && (Object.keys(EMPTY_EXIT) as Array<keyof ExitValues>).some((key) => key !== 'employee_id' && values[key] !== EMPTY_EXIT[key]);
  const guard = useLeaveGuard(dirty, home);
  const chosen = person ?? directory.byId.get(values.employee_id) ?? null;
  const name = chosen ? pick(chosen.full_name_ar, chosen.full_name_en) : '';
  const reason = values.legal_reason;

  const first = useRef(true);
  useEffect(() => {
    if (first.current) first.current = false;
    else headingRef.current?.focus();
  }, [step]);
  // After the heading of the step: a refused field wins.
  useEffect(() => {
    if (tried > 0) formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }, [tried]);

  function change(next: Partial<ExitValues>) {
    setValues((now) => changed(now, next));
    setErrors((now) => Object.fromEntries(Object.entries(now).filter(([key]) => !(key in next))));
    setTrouble(null);
  }

  function goOn(next: Step) {
    openedAt.current = performance.now();
    setStep(next);
  }

  /** Shows what is wrong, on the step where it can be put right. */
  function refuse(wrong: ExitErrors) {
    setErrors(wrong);
    const onType = TYPE_FIELDS.some((field) => wrong[field]);
    setStep(onType ? 'type' : 'details');
    setTried((count) => count + 1);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    // Right after a step opens, this is still the double click on the step before: nobody has read this one yet.
    if (saving || performance.now() - openedAt.current < STEP_PAUSE) return;
    const typed = typeErrors(values);
    if (Object.keys(typed).length > 0) return refuse(typed);
    if (step === 'type') return goOn('details');
    const details = detailErrors(values, today, chosen?.hire_date ?? null);
    if (Object.keys(details).length > 0) return refuse(details);
    setErrors({});
    if (step === 'details') return goOn('review');
    const input = toInput(values);
    if (input) await save(input);
  }

  async function save(input: ExitCaseInput) {
    setSaving(true);
    setTrouble(null);
    const outcome = await callApi(() => exitApi.create(client, input));
    if (outcome.ok) return done(outcome.data.id);
    const { failure } = outcome;
    const taken = hasCode(failure, 'OPEN_CASE');
    const completed = hasCode(failure, 'CASE_COMPLETED');
    if (isUnsure(failure)) maybeStored.current = true;
    if (isUnsure(failure) || taken || completed) return look(input, taken ? 'exists' : completed ? 'gone' : null);
    setSaving(false);
    const wrong = serverErrors(failure);
    // Opened from a file, the form has no field for the employee.
    if (person && wrong.employee_id) return setTrouble({ kind: 'employee' });
    if (Object.keys(wrong).length > 0) return refuse(wrong);
    setTrouble(hasCode(failure, 'SELF_EXIT_CASE') ? { kind: 'own' } : { kind: 'failed', failure });
  }

  /** The answer was lost, or he has an open case: what is there? Sending again is safe, as one employee has one open case. */
  async function look(input: ExitCaseInput, taken: 'exists' | 'gone' | null) {
    const now = mayRead ? await callApi(() => exitApi.openOf(client, input.employee_id)) : null;
    if (now?.ok && maybeStored.current && isOpen(now.data.status) && isSameCase(now.data, input)) return done(now.data.id);
    setSaving(false);
    if (now?.ok) setTrouble({ kind: isOpen(now.data.status) ? 'exists' : 'gone', id: now.data.id });
    else if (now?.failure.code === 'NOT_FOUND') setTrouble({ kind: 'notSaved' });
    else setTrouble(!taken ? { kind: 'unknown' } : taken === 'exists' && maybeStored.current ? { kind: 'maybeOurs' } : { kind: taken, id: null });
  }

  function done(id: string) {
    setSaving(false);
    if (mayRead) guard.goTo(`${EOS_PATHS.exitCase(id)}?new=1`, { replace: true });
    else setSavedUnread(true);
  }

  if (savedUnread) {
    return (
      <EmptyState
        icon={CheckIcon}
        title={t('exit.form.savedTitle', { name })}
        description={t('exit.form.savedUnread')}
        action={
          <Button asChild variant="outline">
            <Link href={home}>{t(person ? 'exit.form.backToFile' : 'calc.back')}</Link>
          </Button>
        }
      />
    );
  }

  const at = STEPS.indexOf(step);
  return (
    <>
      <PageHeader title={name ? t('exit.form.titleFor', { name }) : t('exit.form.title')} subtitle={t('exit.form.subtitle')} />
      <StepList current={at} />
      <form id={FORM_ID} ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="mx-auto flex max-w-160 flex-col gap-5">
        <h2 ref={headingRef} tabIndex={-1} className="text-lg font-semibold outline-none">
          {t(`exit.step.${step}Title`)}
        </h2>
        {step === 'type' ? (
          <>
            {person ? null : (
              <Field label={t('calc.employee')} required error={errors.employee_id ? t(errors.employee_id) : undefined}>
                {(control) => <PersonSelect control={control} directory={directory} value={values.employee_id} without={[mine]} name="employee_id" placeholder={t('calc.pickEmployee')} onChange={(employee_id) => change({ employee_id })} />}
              </Field>
            )}
            <TypeFields values={values} errors={errors} onChange={change} />
          </>
        ) : step === 'details' && reason ? (
          <DetailFields values={values} errors={errors} onChange={change} directory={directory} reason={reason} mine={mine} />
        ) : reason ? (
          <Review values={values} reason={reason} name={name} takeover={directory.name(values.takeover_employee_id)} />
        ) : null}
        {trouble ? <TroubleNote of={trouble} /> : null}
        <div className="flex flex-wrap items-center gap-2 border-t border-border pt-4">
          {/* Its own button for each step: the second click of a double click must not press the next one. */}
          <Button
            key={step}
            type="submit"
            className="max-md:h-11"
            aria-disabled={saving || undefined}
            aria-busy={saving || undefined}
            disabled={trouble?.kind === 'exists' || trouble?.kind === 'gone' || trouble?.kind === 'own'}
          >
            {t(step === 'review' ? (saving ? 'exit.form.saving' : 'exit.form.save') : 'exit.form.next')}
          </Button>
          {at > 0 ? (
            <Button
              type="button"
              variant="outline"
              className="max-md:h-11"
              disabled={saving}
              onClick={() => {
                setErrors({});
                setStep(STEPS[at - 1]!);
              }}
            >
              {t('exit.form.previous')}
            </Button>
          ) : null}
          <Button asChild variant="ghost" className="max-md:h-11">
            <Link href={home}>{t('exit.form.cancel')}</Link>
          </Button>
        </div>
      </form>
      <LeaveDialog guard={guard} />
    </>
  );
}

function TroubleNote({ of: trouble }: { of: Trouble }) {
  const { t } = useEosTranslation();
  if (trouble.kind === 'failed') return <SaveFailureMessage failure={trouble.failure} denied={t('exit.form.denied')} />;
  return (
    <InlineMessage tone={['own', 'exists', 'gone'].includes(trouble.kind) ? 'danger' : 'warning'} role="alert">
      {t(trouble.kind === 'own' ? 'exit.form.own' : `exit.trouble.${trouble.kind}`)}{' '}
      {(trouble.kind === 'exists' || trouble.kind === 'gone') && trouble.id ? (
        <Link href={EOS_PATHS.exitCase(trouble.id)} className="underline underline-offset-4">
          {t(trouble.kind === 'gone' ? 'exit.form.leftCase' : 'exit.form.openCase')}
        </Link>
      ) : null}
    </InlineMessage>
  );
}

function StepList({ current }: { current: number }) {
  const { t } = useEosTranslation();
  return (
    <ol aria-label={t('exit.step.label')} className="mb-6 flex flex-wrap items-center justify-center gap-2.5 border-b border-border pb-4">
      {STEPS.map((step, index) => (
        <li key={step} aria-current={index === current ? 'step' : undefined} className="flex items-center gap-2 text-sm">
          <span className={cn('inline-flex size-6.5 items-center justify-center rounded-badge text-xs', index <= current ? 'bg-primary text-primary-foreground' : 'bg-muted')} aria-hidden={index < current || undefined}>
            {index < current ? <CheckIcon className="size-3.5" /> : index + 1}
          </span>
          <span className={index === current ? 'font-semibold' : 'text-muted-foreground'}>{t(`exit.step.${step}`)}</span>
          {index < current ? <span className="sr-only">({t('exit.step.done')})</span> : null}
        </li>
      ))}
    </ol>
  );
}

/** Third step: everything that will be saved, and what saving does and does not do. */
function Review({ values, reason, name, takeover }: { values: ExitValues; reason: ExitReason; name: string; takeover: string }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const mayPlans = usePermissions().can(PERMISSION.taskRuleManage);
  const input = toInput(values);
  if (!input) return null;
  const day = (value: string | null | undefined) => (value ? dates.civil(value) : null);
  const label = (key: keyof ExitValues) => t(`exit.field.${key}`);
  const missing = (reason === 'DISMISSAL_ART_80' && !input.objection_heard_on) || (reason === 'MUTUAL_AGREEMENT' && !input.consent_on) || (reason === 'RESIGNATION_FULL_AWARD' && !input.art87_case);
  return (
    <>
      <FactCard title={t('exit.case.reason')}>
        <Fact label={label('initiated_by')}>{t(`exit.by.${input.initiated_by}`)}</Fact>
        <Fact label={label('legal_reason')}>
          {t(`exit.reason.${reason}`)}
          <span className="block font-normal text-muted-foreground">{t(`exit.articles.${reason}`)}</span>
        </Fact>
      </FactCard>
      <FactCard title={t('exit.form.days')} note={<NoticeLine values={values} reason={reason} />}>
        <Fact label={label('resignation_submitted_on')}>{day(input.resignation_submitted_on)}</Fact>
        <Fact label={label('notice_date')}>{day(input.notice_date)}</Fact>
        <Fact label={label('last_working_day')}>{day(input.last_working_day)}</Fact>
        <Fact label={label('objection_heard_on')}>{day(input.objection_heard_on)}</Fact>
        <Fact label={label('art87_case')}>{input.art87_case ? t(`exit.art87.${input.art87_case}`) : null}</Fact>
        <Fact label={label('art87_date')}>{day(input.art87_date)}</Fact>
        <Fact label={label('consent_on')}>{day(input.consent_on)}</Fact>
        <Fact label={label('deferred_until')}>{day(input.deferred_until)}</Fact>
        <Fact label={label('deferral_reason')}>{input.deferral_reason}</Fact>
      </FactCard>
      <FactCard title={t('exit.form.company')}>
        <Fact label={label('access_ends')}>{t(`exit.access.${values.access_ends}`)}</Fact>
        <Fact label={label('takeover_employee_id')}>{takeover || t('exit.form.takeoverNone')}</Fact>
        <Fact label={label('rehire_eligible')}>{t(`exit.rehire.${values.rehire_eligible || 'unsaid'}`)}</Fact>
        <Fact label={label('internal_reason')}>{input.internal_reason}</Fact>
      </FactCard>
      {mayPlans ? <PlanLine employeeId={values.employee_id} name={name} /> : null}
      {missing ? <InlineMessage tone="warning">{t(`exit.missing.${reason}`)}</InlineMessage> : null}
      <InlineMessage tone="info">{t('exit.form.draftOnly')}</InlineMessage>
    </>
  );
}

/** Which exit plan he would get today. The server picks it on confirming; nobody chooses it here. */
function PlanLine({ employeeId, name }: { employeeId: string; name: string }) {
  const { t } = useEosTranslation();
  const { t: tasks } = useTasksTranslation();
  const client = useApiClient();
  const pick = usePick();
  const { state } = useApiLoad(() => exitPlansApi.match(client, employeeId), [client, employeeId]);
  let text: ReactNode;
  if (state.status === 'loading') text = tasks('plan.match.loading');
  else if (state.status === 'failed') text = tasks(state.failure.kind === 'denied' ? 'plan.match.denied' : 'plan.match.failed');
  else if (!state.data.plan) text = tasks('plan.match.none', { employee: name });
  else text = tasks('plan.match.gets', { employee: name, plan: pick(state.data.plan.name_ar, state.data.plan.name_en) });
  return (
    <section className="flex flex-col gap-1 rounded-card border border-border bg-card p-4 text-sm">
      <h2 className="text-base font-semibold">{t('exit.form.plan')}</h2>
      <p>{text}</p>
    </section>
  );
}
