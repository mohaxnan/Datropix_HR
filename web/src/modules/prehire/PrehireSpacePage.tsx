import { CircleCheckIcon, FileXIcon, MessageSquareWarningIcon, ShieldCheckIcon, UserCheckIcon } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage, StatePanel } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { companyName, currentMembership, useOptionalSession } from '@/modules/auth/session';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { type PrehireOwn, prehireApi } from './prehireApi';
import {
  type SpaceConflict,
  type SpaceErrors,
  type SpaceValues,
  codeOfPath,
  fieldsOf,
  missingForSubmit,
  spaceConflict,
  spaceServerErrors,
  spaceValues,
  toPrehireData,
  validateSpace,
} from './prehireModel';
import { AddressFields, ListPart, PapersPart, type SpaceForm, ValueFields } from './SpaceParts';

/**
 * `/prehire` — the new hire's own space (T-0264 S1), the only page of a pre-hire session. First the privacy notice
 * (its acceptance is recorded with the version and the time), then the parts HR asked for, his papers, save and send.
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
  const [errors, setErrors] = useState<SpaceErrors>({});
  const [busy, setBusy] = useState<Busy>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [conflict, setConflict] = useState<SpaceConflict | null>(null);
  const [notice, setNotice] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const summaryRef = useRef<HTMLDivElement>(null);
  const unsaved = JSON.stringify(toPrehireData(values, codes)) !== saved;

  // Closing or reloading the tab with unsaved entries asks through the browser.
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
      setNotice(false);
      setErrors((previous) => Object.fromEntries(Object.entries(previous).filter(([path]) => !paths.includes(path) && !paths.includes(codeOfPath(path)))));
    },
  };

  function showProblems(found: SpaceErrors) {
    setErrors(found);
    requestAnimationFrame(() => summaryRef.current?.focus());
  }

  function refused(problem: ApiFailure): void {
    const what = spaceConflict(problem);
    if (what) {
      setConflict(what);
      return;
    }
    const named = spaceServerErrors(problem.details);
    if (Object.keys(named).length > 0) showProblems(named);
    else setFailure(problem);
  }

  /** Saves what is typed; null = not saved, and the page says why. */
  async function save(): Promise<number | null> {
    setFailure(null);
    setNotice(false);
    const found = validateSpace(values, codes, today);
    if (Object.keys(found).length > 0) {
      showProblems(found);
      return null;
    }
    setBusy('saving');
    const data = toPrehireData(values, codes);
    const outcome = await callApi(() => prehireApi.save(client, version, data));
    setBusy(null);
    if (!outcome.ok) {
      refused(outcome.failure);
      return null;
    }
    setSaved(JSON.stringify(data));
    setVersion(outcome.data.space.version);
    setNotice(true);
    return outcome.data.space.version;
  }

  function askToSend() {
    setFailure(null);
    const found = { ...validateSpace(values, codes, today), ...missingForSubmit(values, space.fields, []) };
    if (Object.keys(found).length > 0) {
      showProblems(found);
      return;
    }
    setConfirming(true);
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
    else refused(outcome.failure);
  }

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (busy || !unsaved) return;
    await save();
  }

  const problemCount = Object.keys(errors).length;
  const hasPapers = space.sections.includes('PAPERS');
  return (
    <form noValidate onSubmit={(event) => void onSubmit(event)} className="flex flex-col gap-6">
      {own.returned ? <ReturnedNote returned={own.returned} /> : null}

      <div ref={summaryRef} tabIndex={-1} className="outline-none">
        {conflict ? (
          <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
            <span className="flex-1">{t(`prehire.space.conflict.${conflict}`)}</span>
            <Button type="button" size="sm" variant="outline" onClick={onReload}>
              {t('prehire.space.reload')}
            </Button>
          </InlineMessage>
        ) : problemCount > 0 ? (
          <InlineMessage tone="danger" role="alert">
            {t('prehire.space.problems')}
          </InlineMessage>
        ) : failure ? (
          <SaveFailureMessage failure={failure} />
        ) : null}
      </div>

      {space.sections.map((section) => {
        const fields = fieldsOf(space.fields, section);
        if (section !== 'PAPERS' && fields.length === 0) return null;
        return (
          <section key={section} aria-labelledby={`part-${section}`} className="flex flex-col gap-4 rounded-card border border-border bg-card p-4">
            <div>
              <h2 id={`part-${section}`} className="text-lg font-semibold">
                {t(`prehire.section.${section}`)}
              </h2>
              <p className="text-sm text-muted-foreground">{t(`prehire.sectionHint.${section}`)}</p>
            </div>
            {section === 'PERSONAL' || section === 'BANK' ? (
              <ValueFields form={form} fields={fields} />
            ) : section === 'ADDRESS' ? (
              <AddressFields form={form} fields={fields} />
            ) : section === 'PAPERS' ? (
              <PapersPart papers={space.papers} errors={errors} readOnly={false} />
            ) : (
              fields.map((field) => (
                <ListPart key={field.code} form={form} code={field.code as 'emergency_contacts' | 'dependants' | 'qualifications'} required={field.required} />
              ))
            )}
          </section>
        );
      })}

      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap gap-3">
          <Button type="submit" variant="outline" disabled={busy !== null || conflict !== null || !unsaved}>
            {busy === 'saving' && !confirming ? t('common.saving') : t('prehire.space.save')}
          </Button>
          <Button type="button" disabled={busy !== null || conflict !== null} onClick={askToSend}>
            {t('prehire.space.send')}
          </Button>
        </div>
        <p className="text-sm text-muted-foreground">{t(hasPapers ? 'prehire.space.howSavedPapers' : 'prehire.space.howSaved')}</p>
        <p role="status" aria-live="polite" className={notice && !unsaved ? 'text-sm font-medium text-success-fg' : 'text-sm text-muted-foreground'}>
          {unsaved ? t('prehire.space.dirty') : notice ? t('prehire.space.saved') : t('prehire.space.savedAt', { date: dates.instant(space.updated_at) })}
        </p>
      </div>

      {confirming ? (
        <Dialog open onOpenChange={(open) => (!open && busy === null ? setConfirming(false) : undefined)}>
          <DialogContent closeLabel={t('common.cancel')}>
            <DialogTitle>{t('prehire.space.confirm.title')}</DialogTitle>
            <DialogDescription>{t('prehire.space.confirm.text')}</DialogDescription>
            <DialogFooter>
              <Button type="button" variant="outline" disabled={busy !== null} onClick={() => setConfirming(false)}>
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

/** HR sent his file back (T-0264 S2): its reason as written, shown while the file is with him again. */
function ReturnedNote({ returned }: { returned: NonNullable<PrehireOwn['returned']> }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  return (
    <section aria-labelledby="prehire-returned" className="flex flex-col gap-2 rounded-card border border-warning-border bg-warning-bg p-4 text-warning-fg">
      <h2 id="prehire-returned" className="flex items-center gap-2 text-base font-semibold">
        <MessageSquareWarningIcon className="size-5" aria-hidden="true" />
        {t('prehire.space.returned.title')}
      </h2>
      <p className="text-sm">{t('prehire.space.returned.when', { date: dates.instant(returned.returned_at) })}</p>
      <blockquote className="whitespace-pre-line border-s-4 border-warning-border ps-3 text-sm text-foreground">{returned.reason}</blockquote>
      <p className="text-sm">{t('prehire.space.returned.next')}</p>
    </section>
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
