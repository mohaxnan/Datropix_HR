import { ArrowLeftIcon, ArrowRightIcon, CircleCheckIcon, ClipboardCheckIcon, Trash2Icon, UserXIcon } from 'lucide-react';
import { type FormEvent, useCallback, useRef, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { PrehirePanel } from '@/modules/prehire/PrehirePanel';
import { PREHIRE_PATHS } from '@/modules/prehire/paths';
import type { Progress } from '@/modules/prehire/prehireModel';
import { useMoney } from '../ContractDialog';
import { contractTotal } from '../contractForm';
import {
  FormSection,
  IdentityFields,
  JobFields,
  NameFields,
  type PersonForm,
  PersonalFields,
  SelectField,
  TextField,
  fieldLabelKey,
} from '../EmployeeSections';
import { PEOPLE_PATHS } from '../paths';
import { useBilingual } from '../peopleUi';
import { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ChangedPanel } from './ChangedPanel';
import { DiscardDialog } from './DiscardDialog';
import { DaysLeft } from './DraftListPage';
import {
  DRAFT_STEPS,
  type DraftErrors,
  type DraftField,
  type DraftStep,
  type DraftValues,
  bringTogether,
  contractOf,
  draftProblems,
  draftServerErrors,
  emptyDraft,
  isDirty,
  knownStep,
  problemsOf,
  stepOf,
  switchContract,
  takeSaved,
  asNewPerson,
  toDraftData,
  unsavable,
  valuesFromDraft,
} from './draftModel';
import { type EmployeeDraft, draftsApi, isChanged, isFull, isJoined } from './draftsApi';
import { useLeaveGuard } from './useLeaveGuard';

const linkClasses =
  'inline-flex items-center gap-1 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

function BackLink() {
  const { t } = usePeopleTranslation();
  return (
    <Link href={PEOPLE_PATHS.drafts} className={cn('mb-4', linkClasses)}>
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('draft.page.back')}
    </Link>
  );
}

/** `/people/employee-drafts/<id>`: reads the draft fresh at every opening; nothing of it is kept elsewhere. */
export function DraftFormPage({ id }: { id: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => draftsApi.get(client, id), [client, id]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') {
    return (
      <>
        <BackLink />
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={UserXIcon} title={t('draft.gone.title')} description={t('draft.gone.text')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  // One that was gone and is saved again has another address.
  return <DraftForm initial={state.data} onCreated={(created) => navigate(PEOPLE_PATHS.draft(created), { replace: true })} />;
}

type Busy = 'saving' | 'finishing' | null;

/**
 * A person entered in steps (T-0210). Saved by the button and when a step is left, never while typing.
 * `onCreated`: the first save gave the draft its id (the address changes, the form stays).
 */
export function DraftForm({ initial = null, onCreated }: { initial?: EmployeeDraft | null; onCreated?: (id: string) => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const lookups = usePeopleLookups();

  const [draft, setDraft] = useState<EmployeeDraft | null>(initial);
  const [values, setValues] = useState<DraftValues>(() => (initial ? valuesFromDraft(initial.data) : emptyDraft()));
  /** What the server has: what is typed is compared with it, and brought together with a colleague's. */
  const [saved, setSaved] = useState<DraftValues>(() => (initial ? valuesFromDraft(initial.data) : emptyDraft()));
  const [step, setStep] = useState<DraftStep>(() => knownStep(initial?.data.step));
  /** After the check step was seen, every step marks what it still lacks. */
  const [strict, setStrict] = useState(step === 'check');
  const [refused, setRefused] = useState<DraftErrors>({});
  const [busy, setBusy] = useState<Busy>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [both, setBoth] = useState<DraftField[] | null>(null);
  const [gone, setGone] = useState(false);
  const [notice, setNotice] = useState(false);
  const [discarding, setDiscarding] = useState(false);
  /** T-0264 S2: while a new hire has joined its pre-hire space, the draft is finished by publishing his file. */
  const [prehire, setPrehire] = useState<Progress | null>(null);
  const [joinedRefusal, setJoinedRefusal] = useState(false);
  const onProgress = useCallback((progress: Progress | null) => setPrehire(progress), []);
  /** Set at once, before React draws the disabled button: a second press never makes a second person. */
  const finishing = useRef(false);
  const formRef = useRef<HTMLFormElement>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);

  const unsaved = isDirty(values, saved);
  const guard = useLeaveGuard(unsaved, PEOPLE_PATHS.drafts);
  const problems = draftProblems(values, { today });
  const errors: DraftErrors = strict ? { ...problems, ...refused } : refused;

  function change(next: (prev: DraftValues) => DraftValues, fields: readonly DraftField[]) {
    setValues(next);
    setNotice(false);
    setRefused((prev) => Object.fromEntries(Object.entries(prev).filter(([field]) => !fields.includes(field as DraftField))));
  }

  const form: PersonForm = {
    value: (field) => values[field],
    error: (field) => errors[field],
    set: (field, value) => change((prev) => ({ ...prev, [field]: value }), [field]),
  };

  function show(next: DraftStep, field?: DraftField) {
    setStep(next);
    if (next === 'check') setStrict(true);
    requestAnimationFrame(() => {
      const control = field ? formRef.current?.querySelector<HTMLElement>(`[name="${field}"]`) : null;
      (control ?? headingRef.current)?.focus();
    });
  }

  /** Reads what was saved meanwhile and puts it under what is typed here. */
  async function catchUp(id: string) {
    const now = await callApi(() => draftsApi.get(client, id));
    if (!now.ok) {
      if (now.failure.code === 'NOT_FOUND') setGone(true);
      else setFailure(now.failure);
      return;
    }
    const theirs = valuesFromDraft(now.data.data);
    const merged = bringTogether(saved, values, theirs);
    setDraft(now.data);
    setSaved(theirs);
    setValues((prev) => bringTogether(saved, prev, theirs).values);
    setBoth(merged.both);
  }

  async function refusal(problem: ApiFailure, id: string | null) {
    if (id && isChanged(problem)) return catchUp(id);
    if (isJoined(problem)) return setJoinedRefusal(true);
    if (id && problem.code === 'NOT_FOUND') return setGone(true);
    const named = draftServerErrors(problem.details);
    setRefused(named);
    setFailure(problemsOf('check', named).length > 0 ? null : problem);
  }

  /** Saves what is typed, standing at step `at`; null = not saved, and the page says why. */
  async function save(at: DraftStep, asNew = false): Promise<EmployeeDraft | null> {
    setFailure(null);
    setNotice(false);
    const fresh = asNew ? asNewPerson(values, draft?.data ?? null) : null;
    const [asked] = fresh?.again ?? [];
    if (fresh && asked) {
      // Asked before the save: the saved person opens anew, without what was said here.
      setValues(fresh.values);
      setRefused((prev) => ({ ...prev, ...Object.fromEntries(fresh.again.map((field) => [field, 'draft.gone.number'])) }));
      show(stepOf(asked), asked);
      return null;
    }
    const bad = unsavable(values);
    const [first] = problemsOf('check', bad);
    if (first) {
      setRefused((prev) => ({ ...prev, ...bad }));
      show(stepOf(first), first);
      return null;
    }
    setBusy('saving');
    const known = asNew ? null : draft;
    const data = toDraftData(values, at, fresh ? fresh.stored : draft?.data);
    const outcome = await callApi(() => (known ? draftsApi.update(client, known.id, known.version, data) : draftsApi.create(client, data)));
    if (!outcome.ok) {
      await refusal(outcome.failure, known?.id ?? null);
      setBusy(null);
      return null;
    }
    setBusy(null);
    setDraft(outcome.data);
    setSaved(valuesFromDraft(data));
    setBoth(null);
    setGone(false);
    setNotice(true);
    if (!known) onCreated?.(outcome.data.id);
    return outcome.data;
  }

  async function go(next: DraftStep, field?: DraftField) {
    if (next === step && !field) return;
    if (unsaved && !(await save(next))) return;
    show(next, field);
  }

  async function finish() {
    if (finishing.current) return;
    finishing.current = true;
    try {
      await finishOnce();
    } finally {
      finishing.current = false;
    }
  }

  async function finishOnce() {
    setFailure(null);
    setRefused({});
    if (problemsOf('check', problems).length > 0) {
      headingRef.current?.focus();
      return;
    }
    const ready = unsaved || !draft ? await save('check') : draft;
    if (!ready) return;
    setBusy('finishing');
    const outcome = await callApi(() => draftsApi.finish(client, ready.id, ready.version));
    if (outcome.ok) {
      guard.goTo(PEOPLE_PATHS.employee(outcome.data.id), { replace: true });
      return;
    }
    await refusal(outcome.failure, ready.id);
    setBusy(null);
  }

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (busy || gone) return;
    await save(step);
  }

  const joined = prehire === 'FILLING' || prehire === 'SUBMITTED';
  const index = DRAFT_STEPS.indexOf(step);
  const previous = DRAFT_STEPS[index - 1];
  const next = DRAFT_STEPS[index + 1];
  const nameAr = [saved.first_name_ar, saved.family_name_ar].join(' ').trim();
  const nameEn = [saved.first_name_en, saved.family_name_en].join(' ').trim();
  const name = pick(nameAr, nameEn) || nameAr || nameEn || null;
  const title = draft ? (name ? t('draft.page.title', { name }) : t('draft.page.titleNoName')) : t('draft.page.titleNew');

  return (
    <>
      <BackLink />
      <PageHeader
        title={title}
        subtitle={t('draft.page.subtitle')}
        actions={
          draft && !gone ? (
            <Button variant="outline" onClick={() => setDiscarding(true)}>
              <Trash2Icon aria-hidden="true" />
              {t('draft.page.discard')}
            </Button>
          ) : null
        }
      />
      <div className="flex max-w-4xl flex-col gap-6">
        <p className="text-sm text-muted-foreground">{t('draft.rules')}</p>
        {/* T-0264 S1: a saved draft can be sent to the new hire, who fills the chosen parts himself. */}
        {draft && !gone ? <PrehirePanel draftId={draft.id} onProgress={onProgress} /> : null}
        <Steps step={step} problems={{ ...problems, ...refused }} values={values} disabled={busy !== null || gone} onGo={(to) => void go(to)} />

        {gone ? (
          <InlineMessage tone="warning" role="alert" className="flex flex-col gap-3">
            <p className="font-semibold">{t('draft.gone.title')}</p>
            <p>{t('draft.gone.text')}</p>
            <p>{t('draft.gone.typed')}</p>
            <div className="flex flex-wrap gap-2">
              <Button asChild size="sm" variant="outline">
                <Link href={PEOPLE_PATHS.employees} target="_blank">
                  {t('draft.gone.employees')}
                </Link>
              </Button>
              <Button size="sm" variant="outline" disabled={busy !== null} onClick={() => void save(step, true)}>
                {t('draft.gone.again')}
              </Button>
            </div>
          </InlineMessage>
        ) : null}
        {both && draft ? (
          <ChangedPanel
            both={both}
            values={values}
            theirs={saved}
            unsaved={unsaved}
            lookups={lookups}
            onTake={(field) => {
              change((prev) => takeSaved(prev, saved, field), [field]);
              setBoth(both.filter((one) => one !== field));
            }}
          />
        ) : null}
        {failure ? (
          isFull(failure) ? (
            <InlineMessage tone="warning" role="alert">
              {t('draft.full')}{' '}
              <Link href={PEOPLE_PATHS.drafts} target="_blank" className="underline">
                {t('draft.openList')}
              </Link>
            </InlineMessage>
          ) : (
            <SaveFailureMessage failure={failure} />
          )
        ) : null}

        <form ref={formRef} noValidate onSubmit={(event) => void onSubmit(event)} className="flex flex-col gap-6">
          <div>
            <p className="text-sm text-muted-foreground">{t('draft.page.stepN', { n: index + 1, of: DRAFT_STEPS.length })}</p>
            <h2 ref={headingRef} tabIndex={-1} className="rounded-input text-lg font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring">
              {t(`draft.step.${step}`)}
            </h2>
            <p className="text-sm text-muted-foreground">{t(`draft.stepHint.${step}`)}</p>
          </div>

          {step === 'person' ? (
            <>
              <FormSection title={t('form.section.names')}>
                <NameFields form={form} />
              </FormSection>
              <FormSection title={t('form.section.personal')}>
                <PersonalFields form={form} />
              </FormSection>
            </>
          ) : step === 'job' ? (
            <FormSection title={t('form.section.job')}>
              <JobFields form={form} lookups={lookups} place />
            </FormSection>
          ) : step === 'identity' ? (
            <FormSection title={t('form.section.identity')}>
              <IdentityFields form={form} />
            </FormSection>
          ) : step === 'contract' ? (
            <ContractStep
              form={form}
              values={values}
              onSwitch={(on) => change((prev) => switchContract(prev, on), ['with_contract'])}
            />
          ) : (
            <CheckStep errors={errors} withContract={values.with_contract === 'yes'} onOpen={(field) => void go(stepOf(field), field)} />
          )}

          <div className="flex flex-col gap-3">
            <div className="flex flex-wrap gap-3">
              {previous ? (
                <Button type="button" variant="outline" disabled={busy !== null || gone} onClick={() => void go(previous)}>
                  <ArrowRightIcon className="ltr:rotate-180" aria-hidden="true" />
                  {t('draft.page.previous')}
                </Button>
              ) : null}
              {next ? (
                <Button type="button" disabled={busy !== null || gone} onClick={() => void go(next)}>
                  {t('draft.page.next')}
                  <ArrowLeftIcon className="ltr:rotate-180" aria-hidden="true" />
                </Button>
              ) : draft && (joined || joinedRefusal) ? (
                <Button asChild>
                  <Link href={PREHIRE_PATHS.review(draft.id)}>
                    <ClipboardCheckIcon aria-hidden="true" />
                    {t('draft.check.review')}
                  </Link>
                </Button>
              ) : (
                <Button type="button" disabled={busy !== null || gone} onClick={() => void finish()}>
                  {busy === 'finishing' ? t('draft.check.finishing') : t('draft.check.finish')}
                </Button>
              )}
              <Button type="submit" variant="outline" disabled={busy !== null || gone || !unsaved}>
                {busy === 'saving' ? t('common.saving') : t('draft.page.save')}
              </Button>
            </div>
            {draft && (joined || joinedRefusal) && !next ? (
              <InlineMessage tone="info" role={joinedRefusal ? 'alert' : undefined}>
                {t(prehire === 'FILLING' ? 'draft.check.joinedFilling' : 'draft.check.joined')}
              </InlineMessage>
            ) : null}
            <p className="text-sm text-muted-foreground">{t('draft.page.howSaved')}</p>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
              <span role="status" aria-live="polite" className={notice && !unsaved ? 'font-medium text-success-fg' : 'text-muted-foreground'}>
                {unsaved ? t('draft.page.dirty') : notice ? t('draft.page.saved') : draft ? '' : t('draft.page.notSaved')}
              </span>
              {draft ? (
                <>
                  <span className="text-muted-foreground">{t('draft.page.savedAt', { date: dates.instant(draft.updated_at) })}</span>
                  <DaysLeft expiresAt={draft.expires_at} />
                </>
              ) : null}
            </div>
          </div>
        </form>
      </div>

      {discarding && draft ? (
        <DiscardDialog id={draft.id} name={name} onClose={() => setDiscarding(false)} onDone={() => guard.goTo(PEOPLE_PATHS.drafts, { replace: true })} />
      ) : null}
      {guard.asking ? (
        <LeaveDialog
          canSave={!gone}
          saving={busy !== null}
          onStay={guard.stay}
          onLeave={guard.leave}
          onSave={() => {
            void save(step).then((done) => {
              if (done) guard.leave();
              else guard.stay();
            });
          }}
        />
      ) : null}
    </>
  );
}

/** The steps, each with what it still lacks; any of them can be opened at any time. */
function Steps({
  step,
  problems,
  values,
  disabled,
  onGo,
}: {
  step: DraftStep;
  problems: DraftErrors;
  values: DraftValues;
  disabled: boolean;
  onGo: (step: DraftStep) => void;
}) {
  const { t } = usePeopleTranslation();
  return (
    <nav aria-label={t('draft.page.steps')}>
      <ol className="grid grid-cols-1 gap-2 sm:grid-cols-5">
        {DRAFT_STEPS.map((one, index) => {
          const left = problemsOf(one, problems).length;
          const state =
            one === 'contract' && !values.with_contract ? t('draft.state.optional') : left === 0 ? t('draft.state.done') : t('draft.state.todo', { count: left });
          return (
            <li key={one}>
              <button
                type="button"
                disabled={disabled}
                aria-current={one === step ? 'step' : undefined}
                onClick={() => onGo(one)}
                className={cn(
                  'flex w-full items-center justify-between gap-2 rounded-input border px-3 py-2 text-start text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 sm:h-full sm:flex-col sm:items-start sm:justify-start sm:gap-1',
                  one === step ? 'border-primary bg-accent font-semibold text-accent-foreground' : 'border-border hover:bg-accent',
                )}
              >
                <span>
                  {index + 1}. {t(`draft.step.${one}`)}
                </span>
                {one === 'check' ? null : <span className="text-xs font-normal text-muted-foreground">{state}</span>}
              </button>
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

function ContractStep({ form, values, onSwitch }: { form: PersonForm; values: DraftValues; onSwitch: (on: boolean) => void }) {
  const { t } = usePeopleTranslation();
  const money = useMoney();
  const on = values.with_contract === 'yes';
  const total = contractTotal(contractOf(values));
  return (
    <div className="flex flex-col gap-4">
      <label className="inline-flex min-h-(--control-height) items-center gap-2 text-sm font-medium">
        <input type="checkbox" name="with_contract" className="size-4 accent-primary" checked={on} onChange={(event) => onSwitch(event.target.checked)} />
        {t('draft.withContract')}
      </label>
      {on ? (
        <>
          <FormSection title={t('draft.contractLabel')}>
            <SelectField
              form={form}
              field="contract.contract_type"
              required
              options={[
                { value: 'INDEFINITE', label: t('contractType.INDEFINITE') },
                { value: 'FIXED', label: t('contractType.FIXED') },
              ]}
            />
            <TextField form={form} field="contract.weekly_hours" required inputMode="numeric" hint={t('contractForm.hint.hours')} />
            <TextField form={form} field="contract.start_date" required type="date" />
            {values['contract.contract_type'] === 'FIXED' ? <TextField form={form} field="contract.end_date" required type="date" /> : null}
            <TextField form={form} field="contract.probation_end_date" type="date" hint={t('contractForm.hint.probation')} />
          </FormSection>
          <FormSection title={t('contractForm.salary')}>
            <TextField form={form} field="contract.basic_salary" required inputMode="decimal" />
            <TextField form={form} field="contract.housing_allowance" required inputMode="decimal" />
            <TextField form={form} field="contract.other_allowances" required inputMode="decimal" />
            <p className="text-sm sm:col-span-2" aria-live="polite">
              {t('contractForm.total')}: <strong>{total === null ? '—' : money(total)}</strong>
            </p>
          </FormSection>
        </>
      ) : (
        <p className="text-sm text-muted-foreground">{t('draft.withoutContract')}</p>
      )}
    </div>
  );
}

/** Every missing or wrong field at once; each leads to its step. */
function CheckStep({ errors, withContract, onOpen }: { errors: DraftErrors; withContract: boolean; onOpen: (field: DraftField) => void }) {
  const { t } = usePeopleTranslation();
  const left = problemsOf('check', errors);
  return (
    <div className="flex flex-col gap-4">
      {left.length === 0 ? (
        <InlineMessage tone="success" className="flex items-center gap-2">
          <CircleCheckIcon className="size-4 shrink-0" aria-hidden="true" />
          {t('draft.check.none')}
        </InlineMessage>
      ) : (
        <>
          <InlineMessage tone="warning" role="alert">
            {t('draft.check.todo')}
          </InlineMessage>
          {DRAFT_STEPS.filter((step) => step !== 'check' && problemsOf(step, errors).length > 0).map((step) => (
            <section key={step} className="rounded-card border border-border p-4">
              <h3 className="mb-2 text-sm font-semibold">{t(`draft.step.${step}`)}</h3>
              <ul className="flex flex-col">
                {problemsOf(step, errors).map((field) => (
                  <li key={field} className="flex flex-wrap items-center gap-x-3 text-sm">
                    <button type="button" className={cn('min-h-(--control-height) underline', linkClasses)} onClick={() => onOpen(field)}>
                      {field === 'with_contract' ? t('draft.contractLabel') : t(fieldLabelKey(field))}
                    </button>
                    <span className="text-muted-foreground">{t(errors[field]!)}</span>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </>
      )}
      <p className="text-sm text-muted-foreground">{t(withContract ? 'draft.check.withContract' : 'draft.check.withoutContract')}</p>
    </div>
  );
}

function LeaveDialog({
  canSave,
  saving,
  onStay,
  onLeave,
  onSave,
}: {
  canSave: boolean;
  saving: boolean;
  onStay: () => void;
  onLeave: () => void;
  onSave: () => void;
}) {
  const { t } = usePeopleTranslation();
  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onStay() : undefined)}>
      <DialogContent closeLabel={t('draft.leave.stay')}>
        <DialogTitle>{t('draft.leave.title')}</DialogTitle>
        <DialogDescription>{t('draft.leave.text')}</DialogDescription>
        <DialogFooter>
          <Button type="button" variant="outline" disabled={saving} onClick={onStay}>
            {t('draft.leave.stay')}
          </Button>
          <Button type="button" variant="outline" disabled={saving} onClick={onLeave}>
            {t('draft.leave.leave')}
          </Button>
          {canSave ? (
            <Button type="button" disabled={saving} onClick={onSave}>
              {saving ? t('common.saving') : t('draft.leave.save')}
            </Button>
          ) : null}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
