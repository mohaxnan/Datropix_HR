import type { ApiClient } from '@datropix/api-client';
import { CircleCheckIcon, FileXIcon, ShieldCheckIcon, UserCheckIcon } from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useRef, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage, StatePanel } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { companyName, currentMembership, useOptionalSession } from '@/modules/auth/session';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { PREHIRE_PATHS } from './paths';
import { type PrehireOwn, type PrehirePaper, prehireApi } from './prehireApi';
import {
  type ListCode,
  type SpaceConflict,
  type SpaceErrors,
  type SpaceValues,
  codeOfPath,
  missingForSubmit,
  spaceConflict,
  spaceServerErrors,
  spaceValues,
  toPrehireData,
  validateSpace,
} from './prehireModel';
import { AddressFields, ListPart, PapersPart, type SpaceForm, ValueFields } from './SpaceParts';
import { FoldedReturnedNote, ProblemElsewhere, ProblemLinks, ProgressLine, ReturnedNote, ReviewBlocks, StartScreen, type StepStates, stepHref } from './SpaceSteps';
import { type StepId, nothingSaved, orderedPaths, resumeStep, stepOfPath, stepParam, stepState, stepsOf } from './stepsModel';
import { setUnsavedEntries } from './unsavedEntries';

/**
 * `/prehire` — the new hire's own space (T-0264 S1), the only page of a pre-hire session. First the privacy notice
 * (its acceptance is recorded with the version and the time), then the parts HR asked for one step at a time (S3),
 * his papers, a review and the send.
 * Nothing he enters reaches his employee file before HR has looked at it (S2).
 */
export function PrehireSpacePage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => prehireApi.own(client), [client]);
  const space = state.status === 'ready' ? state.data.space : null;
  const filling = space?.status === 'OPEN';
  const reading = space !== null && filling && space.privacy_accepted_version !== space.privacy_notice_version;
  return (
    <div className="flex flex-col gap-6">
      <header className="flex flex-col gap-1">
        <h1 className="text-2xl font-semibold">{t('prehire.space.title')}</h1>
        {filling ? <p className="text-sm text-muted-foreground">{t(reading ? 'prehire.space.subtitle' : 'prehire.space.formSubtitle')}</p> : null}
      </header>
      {state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : state.status === 'failed' ? (
        state.failure.code === 'NOT_FOUND' ? (
          <Gone />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )
      ) : state.data.space.status === 'SUBMITTED' ? (
        <Finished own={state.data} />
      ) : state.data.space.status === 'HIRED' ? (
        <StatePanel icon={UserCheckIcon} title={t('prehire.space.hired.title')} description={t('prehire.space.hired.text')} />
      ) : state.data.space.status === 'CLOSED' ? (
        <Gone />
      ) : reading ? (
        <PrivacyStep own={state.data} onAccepted={setData} onReload={reload} />
      ) : (
        // A new version (read again after a conflict) starts the form from what the server has.
        <SpaceEditor key={`${state.data.space.id}:${state.data.space.version}`} own={state.data} onSaved={setData} onReload={reload} />
      )}
    </div>
  );
}

/** No live space: never invited, cancelled, or the company finished his file meanwhile. */
function Gone() {
  const { t } = usePeopleTranslation();
  return <EmptyState icon={FileXIcon} title={t('prehire.space.gone.title')} description={t('prehire.space.gone.text')} />;
}

/** Who collects his data: the company's display name, else the name of his sign-in (the one at the top of the page). */
function useCompanyName(own: PrehireOwn): string {
  const { i18n } = usePeopleTranslation();
  const session = useOptionalSession();
  const english = i18n.language === 'en';
  const named = (english ? own.company_name_en || own.company_name_ar : own.company_name_ar || own.company_name_en)?.trim();
  if (named) return named;
  const state = session?.state;
  const membership = state?.status === 'signed-in' ? currentMembership(state.session) : undefined;
  return membership ? companyName(membership, i18n.language) : '';
}

/** The notice before anything is entered; "I have read it" is sent with the version shown. */
function PrivacyStep({ own, onAccepted, onReload }: { own: PrehireOwn; onAccepted: (own: PrehireOwn) => void; onReload: () => void }) {
  const { t } = usePeopleTranslation();
  const company = useCompanyName(own);
  const client = useApiClient();
  const [read, setRead] = useState(false);
  const [missing, setMissing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [changed, setChanged] = useState(false);
  const version = own.space.privacy_notice_version;
  const again = own.space.privacy_accepted_version !== null;

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!read) {
      setMissing(true);
      return;
    }
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => prehireApi.acceptPrivacy(client, version));
    setSaving(false);
    if (outcome.ok) onAccepted(outcome.data);
    else if (spaceConflict(outcome.failure) === 'NOTICE_CHANGED') setChanged(true);
    else setFailure(outcome.failure);
  }

  return (
    <form noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-6">
      <section aria-labelledby="prehire-notice" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
        <h2 id="prehire-notice" className="flex items-center gap-2 text-lg font-semibold">
          <ShieldCheckIcon className="size-5 text-primary" aria-hidden="true" />
          {t('prehire.notice.title')}
        </h2>
        {again ? <InlineMessage tone="info">{t('prehire.notice.newVersion')}</InlineMessage> : null}
        {(['who', 'what', 'why', 'who_sees', 'until', 'rights'] as const).map((part) => (
          <div key={part} className="flex flex-col gap-1">
            <h3 className="text-sm font-semibold">{t(`prehire.notice.${part}.title`)}</h3>
            <p className="max-w-prose text-sm">{t(`prehire.notice.${part}.text`, { company })}</p>
          </div>
        ))}
        <p className="text-xs text-muted-foreground">
          {t('prehire.notice.version')} <bdi dir="ltr">{version}</bdi>
        </p>
      </section>
      {changed ? (
        <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
          <span className="flex-1">{t('prehire.space.conflict.NOTICE_CHANGED')}</span>
          <Button type="button" size="sm" variant="outline" onClick={onReload}>
            {t('prehire.space.reload')}
          </Button>
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
      <div className="flex flex-col gap-2">
        <label className="inline-flex min-h-(--control-height) items-start gap-2 text-sm font-medium">
          <input
            type="checkbox"
            name="privacy_read"
            checked={read}
            aria-invalid={missing ? true : undefined}
            aria-describedby={missing ? 'prehire-notice-missing' : undefined}
            onChange={(event) => {
              setRead(event.target.checked);
              setMissing(false);
            }}
            className="mt-0.5 size-4 accent-primary"
          />
          {t('prehire.notice.accept')}
        </label>
        {missing ? (
          <p id="prehire-notice-missing" className="text-xs font-medium text-danger-fg">
            {t('prehire.notice.acceptFirst')}
          </p>
        ) : null}
        <div>
          <Button type="submit" disabled={saving}>
            {saving ? t('common.saving') : t('prehire.notice.continue')}
          </Button>
        </div>
      </div>
    </form>
  );
}

type Busy = 'saving' | 'sending' | null;
/** After a refused save or send: which one (the box on a step says it differently). */
type Refusal = 'save' | 'send' | null;
type After = 'next' | 'review' | 'stay';

/** Paper states only: an upload does not change `version`, so the values and the version in memory stay (spec §5, A1). */
async function readPapers(client: ApiClient): Promise<PrehirePaper[] | null> {
  const outcome = await callApi(() => prehireApi.own(client));
  return outcome.ok ? outcome.data.space.papers : null;
}

/** The control of a field path in the open step (`national_address.city`, `mobile`, a list has none), or null. */
function controlOf(form: HTMLFormElement | null, path: string): HTMLElement | null {
  if (!form) return null;
  const code = codeOfPath(path);
  return form.querySelector<HTMLElement>(`[name="${path}"]`) ?? form.querySelector<HTMLElement>(`[name="${code}"], [name^="${code}."]`);
}

/**
 * His form, one step at a time (T-0264 S3, spec ux/19): one set of values for the whole form; each save sends the
 * whole form (the server replaces his submission); moving between steps never loses what he typed. The open step is
 * in the address (`?step=`), so the phone's Back goes to the step seen before.
 */
function SpaceEditor({ own, onSaved, onReload }: { own: PrehireOwn; onSaved: (own: PrehireOwn) => void; onReload: () => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const { space } = own;
  const codes = space.fields.map((field) => field.code);
  const [values, setValues] = useState<SpaceValues>(() => spaceValues(own.data));
  const [saved, setSaved] = useState(() => JSON.stringify(toPrehireData(spaceValues(own.data), codes)));
  const [version, setVersion] = useState(space.version);
  const [papers, setPapers] = useState<readonly PrehirePaper[]>(space.papers);
  const [errors, setErrors] = useState<SpaceErrors>({});
  const [refusal, setRefusal] = useState<Refusal>(null);
  const [busy, setBusy] = useState<Busy>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [conflict, setConflict] = useState<SpaceConflict | null>(null);
  const [notice, setNotice] = useState<'saved' | 'later' | null>(null);
  const [confirming, setConfirming] = useState(false);
  // The step opened from the review's "Edit": saving it goes back to the review (D3).
  const [returnTo, setReturnTo] = useState<StepId | null>(null);
  // The first screen: nothing saved yet, or HR sent the file back (§4.1).
  const [atStart] = useState(() => own.returned != null || nothingSaved(own.data, space.papers));
  const summaryRef = useRef<HTMLDivElement>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const sendRef = useRef<HTMLButtonElement>(null);
  const focusPath = useRef<string | null>(null);
  const unsaved = JSON.stringify(toPrehireData(values, codes)) !== saved;

  const steps = useMemo(() => stepsOf(space), [space]);
  const states: StepStates = new Map(steps.map((step) => [step.id, stepState(step, values, papers)]));
  const requested = stepParam(useLocationSearch());
  const current = steps.find((step) => step.id === requested) ?? null;
  const at = current ? steps.indexOf(current) : -1;
  const shown: StepId | 'start' | null = current?.id ?? (atStart ? 'start' : null);

  // No step in the address, or one not on his form: the start screen, else where he stopped (D6). Replaced, not pushed.
  useEffect(() => {
    if (current) return;
    const resume = resumeStep(steps, values, papers, { atStart });
    if (resume) navigate(stepHref(resume), { replace: true });
    else if (requested !== null) navigate(PREHIRE_PATHS.space, { replace: true });
  }, [current, requested, steps, values, papers, atStart]);

  // A step opens: the page starts at its top and focus goes to its title (or to the field a "missing" link names).
  const opened = useRef(false);
  useEffect(() => {
    if (shown === null) return;
    const first = !opened.current;
    opened.current = true;
    // The first screen of a page load keeps the browser's focus; after the notice (its button is gone) it moves.
    if (first && document.activeElement && document.activeElement !== document.body) return;
    document.documentElement.scrollTop = 0;
    const control = focusPath.current ? controlOf(formRef.current, focusPath.current) : null;
    focusPath.current = null;
    (control ?? headingRef.current)?.focus();
  }, [shown]);

  // Leaving the papers step and opening the review read the papers' states again (§5).
  const lastStep = useRef<StepId | null>(null);
  const currentId = current?.id ?? null;
  useEffect(() => {
    const was = lastStep.current;
    lastStep.current = currentId;
    if (currentId !== 'review' && !(was === 'papers' && currentId !== 'papers')) return;
    let live = true;
    void readPapers(client).then((read) => {
      if (live && read) setPapers(read);
    });
    return () => {
      live = false;
    };
  }, [client, currentId]);

  // Closing or reloading the tab with unsaved entries asks through the browser; signing out asks in the frame (u800-6).
  useEffect(() => {
    setUnsavedEntries(unsaved);
    return () => setUnsavedEntries(false);
  }, [unsaved]);
  useEffect(() => {
    if (!unsaved) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [unsaved]);

  const form: SpaceForm = {
    values,
    errors,
    disabled: busy !== null || conflict !== null,
    change: (next, paths) => {
      setValues(next);
      setNotice(null);
      setErrors((previous) => Object.fromEntries(Object.entries(previous).filter(([path]) => !paths.includes(path) && !paths.includes(codeOfPath(path)))));
    },
  };

  /** Opens a step (never saves, never checks: D4); `path` = the field to focus there. */
  function go(id: StepId, { fromReview = false, path = null }: { fromReview?: boolean; path?: string | null } = {}) {
    setReturnTo(fromReview ? id : null);
    setNotice((was) => (was === 'later' ? null : was));
    focusPath.current = path;
    navigate(stepHref(id));
  }

  function showProblems(found: SpaceErrors, kind: Exclude<Refusal, null>) {
    setErrors(found);
    setRefusal(kind);
    requestAnimationFrame(() => summaryRef.current?.focus());
  }

  function refused(problem: ApiFailure, kind: Exclude<Refusal, null>): void {
    const what = spaceConflict(problem);
    if (what) {
      setConflict(what);
      return;
    }
    const named = spaceServerErrors(problem.details);
    if (Object.keys(named).length > 0) showProblems(named, kind);
    else setFailure(problem);
  }

  /** Checks the format of the whole form, then saves it when it changed; null = not saved, and the page says why. */
  async function save(): Promise<number | null> {
    setFailure(null);
    setNotice(null);
    const found = validateSpace(values, codes, today);
    if (Object.keys(found).length > 0) {
      showProblems(found, 'save');
      return null;
    }
    if (!unsaved) return version;
    setBusy('saving');
    const data = toPrehireData(values, codes);
    const outcome = await callApi(() => prehireApi.save(client, version, data));
    setBusy(null);
    if (!outcome.ok) {
      refused(outcome.failure, 'save');
      return null;
    }
    setSaved(JSON.stringify(data));
    setVersion(outcome.data.space.version);
    setErrors({});
    setRefusal(null);
    setNotice('saved');
    return outcome.data.space.version;
  }

  async function saveThen(after: After) {
    if (busy !== null || conflict !== null || !current) return;
    if ((await save()) === null) return;
    if (after === 'stay') setNotice('later');
    else go(after === 'review' ? 'review' : steps[at + 1]!.id);
  }

  function askToSend() {
    setFailure(null);
    const found = { ...validateSpace(values, codes, today), ...missingForSubmit(values, space.fields, papers) };
    if (Object.keys(found).length > 0) {
      showProblems(found, 'send');
      return;
    }
    setConfirming(true);
  }

  function closeConfirm() {
    setConfirming(false);
    requestAnimationFrame(() => sendRef.current?.focus());
  }

  async function send() {
    const ready = unsaved ? await save() : version;
    if (ready === null) {
      setConfirming(false);
      return;
    }
    setBusy('sending');
    const outcome = await callApi(() => prehireApi.submit(client, ready));
    setBusy(null);
    setConfirming(false);
    if (outcome.ok) onSaved(outcome.data);
    else refused(outcome.failure, 'send');
  }

  async function refreshPapers() {
    const read = await readPapers(client);
    if (read) setPapers(read);
  }

  // Enter in a field (a phone's "Go") saves and stays (D5). A list dialog's own form (in a portal) bubbles here too.
  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (event.target !== event.currentTarget) return;
    if (current && current.id !== 'review') await saveThen('stay');
  }

  if (!current) {
    return atStart && requested === null ? (
      <StartScreen steps={steps} states={states} returned={own.returned ?? null} headingRef={headingRef} onStart={() => go(own.returned ? 'review' : steps[0]!.id)} />
    ) : null;
  }

  const onReview = current.id === 'review';
  const ordered = orderedPaths(steps, errors);
  const here = ordered.filter((path) => stepOfPath(steps, path)?.id === current.id);
  const otherPath = refusal === 'save' && here.length === 0 ? ordered.find((path) => stepOfPath(steps, path) !== null) : undefined;
  const otherStep = otherPath ? stepOfPath(steps, otherPath) : null;
  const openProblem = (id: StepId, path: string) => go(id, { fromReview: onReview, path });
  const disabled = busy !== null || conflict !== null;
  const previous = at > 0 ? steps[at - 1]! : null;

  const box = conflict ? (
    <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
      <span className="flex-1">{t(`prehire.space.conflict.${conflict}`)}</span>
      <Button type="button" size="sm" variant="outline" onClick={onReload}>
        {t('prehire.space.reload')}
      </Button>
    </InlineMessage>
  ) : onReview && refusal && ordered.length > 0 ? (
    <InlineMessage tone="danger" role="alert" className="flex flex-col gap-2">
      <span className="font-medium">{t('prehire.steps.review.missingTitle')}</span>
      <ProblemLinks steps={steps} errors={errors} papers={papers} onOpen={openProblem} />
    </InlineMessage>
  ) : refusal && here.length > 0 ? (
    <InlineMessage tone="danger" role="alert">
      {t('prehire.space.problems')}
    </InlineMessage>
  ) : otherStep && otherPath ? (
    <InlineMessage tone="danger" role="alert">
      <ProblemElsewhere step={otherStep} path={otherPath} onOpen={openProblem} />
    </InlineMessage>
  ) : failure ? (
    <SaveFailureMessage failure={failure} />
  ) : null;

  const status = (
    <p role="status" aria-live="polite" className={notice && !unsaved ? 'text-sm font-medium text-success-fg' : 'text-sm text-muted-foreground'}>
      {unsaved
        ? t('prehire.space.dirty')
        : notice === 'later'
          ? t('prehire.steps.savedLater')
          : notice === 'saved'
            ? t('prehire.space.saved')
            : t('prehire.space.savedAt', { date: dates.instant(space.updated_at) })}
    </p>
  );

  return (
    <form ref={formRef} noValidate onSubmit={(event) => void onSubmit(event)} className="flex flex-col gap-6">
      <div className="flex flex-col gap-2">
        <ProgressLine steps={steps} current={current.id} states={states} progressId="prehire-progress" onOpen={(id) => go(id)} />
        {own.returned && !onReview ? <FoldedReturnedNote returned={own.returned} /> : null}
      </div>

      <section aria-labelledby="prehire-progress prehire-step" className="flex flex-col gap-4 rounded-card border border-border bg-card p-4">
        <div>
          <h2 id="prehire-step" ref={headingRef} tabIndex={-1} className="text-lg font-semibold outline-none">
            {t(current.titleKey)}
          </h2>
          <p className="text-sm text-muted-foreground">{t(current.hintKey)}</p>
        </div>
        {onReview && own.returned ? <ReturnedNote returned={own.returned} headingLevel={3} /> : null}
        <div ref={summaryRef} tabIndex={-1} className="outline-none">
          {box}
        </div>
        {onReview ? (
          <ReviewBlocks steps={steps} states={states} data={toPrehireData(values, codes)} papers={papers} onEdit={(id) => go(id, { fromReview: true })} />
        ) : current.id === 'address' ? (
          <AddressFields form={form} fields={current.fields} />
        ) : current.id === 'papers' ? (
          <PapersPart papers={papers} errors={errors} readOnly={false} />
        ) : current.id === 'emergency' || current.id === 'family' || current.id === 'education' ? (
          current.fields.map((field) => <ListPart key={field.code} form={form} code={field.code as ListCode} required={field.required} />)
        ) : (
          <ValueFields form={form} fields={current.fields} />
        )}
      </section>

      <div className="flex flex-col gap-3">
        {onReview ? (
          <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap">
            {papers.some((paper) => paper.files.being_checked > 0) ? (
              <Button type="button" variant="outline" className="w-full sm:w-auto" onClick={() => void refreshPapers()}>
                {t('prehire.steps.refreshPapers')}
              </Button>
            ) : null}
            <Button ref={sendRef} type="button" className="w-full sm:w-auto" disabled={disabled} onClick={askToSend}>
              {t('prehire.space.send')}
            </Button>
            {previous ? (
              <Button type="button" variant="outline" className="w-full sm:w-auto" disabled={busy !== null} onClick={() => go(previous.id)}>
                {t('prehire.steps.previous')}
              </Button>
            ) : null}
          </div>
        ) : (
          <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap">
            <Button type="button" className="w-full sm:w-auto" disabled={disabled} onClick={() => void saveThen(returnTo === current.id ? 'review' : 'next')}>
              {busy === 'saving' ? t('common.saving') : t(returnTo === current.id ? 'prehire.steps.backToReview' : 'prehire.steps.next')}
            </Button>
            {previous ? (
              <Button type="button" variant="outline" className="w-full sm:w-auto" disabled={busy !== null} onClick={() => go(previous.id)}>
                {t('prehire.steps.previous')}
              </Button>
            ) : null}
            {/* The form's only submit button: Enter in a field presses it (D5). */}
            <Button type="submit" variant="ghost" className="w-full sm:w-auto" disabled={disabled}>
              {t('prehire.steps.saveLater')}
            </Button>
          </div>
        )}
        {onReview ? null : <p className="text-sm text-muted-foreground">{t(current.id === 'papers' ? 'prehire.steps.papersSaved' : 'prehire.space.howSaved')}</p>}
        {status}
      </div>

      {confirming ? (
        <Dialog open onOpenChange={(open) => (!open && busy === null ? closeConfirm() : undefined)}>
          <DialogContent closeLabel={t('common.cancel')}>
            <DialogTitle>{t('prehire.space.confirm.title')}</DialogTitle>
            <DialogDescription>{t('prehire.space.confirm.text')}</DialogDescription>
            <DialogFooter>
              <Button type="button" variant="outline" disabled={busy !== null} onClick={closeConfirm}>
                {t('prehire.space.confirm.back')}
              </Button>
              <Button type="button" disabled={busy !== null} onClick={() => void send()}>
                {busy ? t('prehire.space.sending') : t('prehire.space.confirm.send')}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </form>
  );
}

/** He sent his file: what happens next, and the papers he gave (open only). */
function Finished({ own }: { own: PrehireOwn }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { space } = own;
  return (
    <div className="flex flex-col gap-6">
      <StatePanel
        icon={CircleCheckIcon}
        title={t('prehire.space.sent.title')}
        description={space.submitted_at ? t('prehire.space.sent.text', { date: dates.instant(space.submitted_at) }) : t('prehire.space.sent.textNoDate')}
      />
      {space.papers.length > 0 ? (
        <section aria-labelledby="part-papers-sent" className="flex flex-col gap-4 rounded-card border border-border bg-card p-4">
          <h2 id="part-papers-sent" className="text-lg font-semibold">
            {t('prehire.section.PAPERS')}
          </h2>
          <PapersPart papers={space.papers} errors={{}} readOnly />
        </section>
      ) : null}
    </div>
  );
}
