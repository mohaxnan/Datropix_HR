import { ArrowRightIcon, CheckIcon, FileXIcon, LockIcon, PencilIcon, SendIcon, Undo2Icon, UndoIcon, UserCheckIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState, SaveFailureMessage, StatePanel } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { type PrehireData, type PrehireReview, type PrehireSection, prehireApi } from './prehireApi';
import { fieldsOf, type SpaceErrors } from './prehireModel';
import { PapersPart } from './SpaceParts';
import { PublishDialog, SendBackDialog } from './ReviewDialogs';
import { SectionEditor, SectionLookBadge, SectionValues } from './ReviewParts';
import {
  type ReadProblem,
  type ReviewRefusal,
  codesOf,
  editServerErrors,
  hasPrivateFields,
  isPrivateSection,
  lookOf,
  needsReload,
  onlyCodes,
  publishNeedsPersonalWrite,
  readProblem,
  reviewRefusal,
} from './reviewModel';

const linkClasses =
  'mb-4 inline-flex items-center gap-1 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

function BackLink({ draftId }: { draftId: string }) {
  const { t } = usePeopleTranslation();
  return (
    <Link href={PEOPLE_PATHS.draft(draftId)} className={linkClasses}>
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('prehire.review.back')}
    </Link>
  );
}

/**
 * `/people/employee-drafts/<id>/review` (T-0264 S2): HR reads the file a new hire sent, section by section beside the
 * draft, accepts each section as sent or with its own values, sends the whole file back with a reason, or publishes it
 * into the employee file. Read fresh at every opening; a 403 says which right is missing.
 */
export function PrehireReviewPage({ draftId }: { draftId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => prehireApi.review(client, draftId), [client, draftId]);
  return (
    <>
      <BackLink draftId={draftId} />
      <PageHeader title={t('prehire.review.title')} subtitle={t('prehire.review.subtitle')} />
      {state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : state.status === 'failed' ? (
        state.failure.kind === 'denied' ? (
          <DeniedState draftId={draftId} failure={state.failure} />
        ) : (
          <ReadFailure draftId={draftId} failure={state.failure} privateForm={null} onRetry={reload} />
        )
      ) : (
        <ReviewBody key={state.data.space.id} draftId={draftId} review={state.data} onChange={setData} onReload={reload} />
      )}
    </>
  );
}

/** A 403 carries no reason: the space's form (read without his values) tells whether the personal-data right is missing. */
function DeniedState({ draftId, failure }: { draftId: string; failure: ApiFailure }) {
  const client = useApiClient();
  const { state } = useApiLoad(() => prehireApi.status(client, draftId), [client, draftId]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  const privateForm = state.status === 'ready' && state.data.space ? hasPrivateFields(state.data.space.fields) : false;
  return <ReadFailure draftId={draftId} failure={failure} privateForm={privateForm} onRetry={() => undefined} />;
}

/** Nothing to review: not sent (yet, or again), no live space, or a right is missing. */
function ReadFailure({ draftId, failure, privateForm, onRetry }: { draftId: string; failure: ApiFailure; privateForm: boolean | null; onRetry: () => void }) {
  const { t } = usePeopleTranslation();
  const problem: ReadProblem | null = readProblem(failure, privateForm);
  if (!problem) return <ApiFailureState failure={failure} onRetry={onRetry} />;
  const back = (
    <Button asChild variant="outline">
      <Link href={PEOPLE_PATHS.draft(draftId)}>{t('prehire.review.back')}</Link>
    </Button>
  );
  const icon = problem === 'NOT_SUBMITTED' ? SendIcon : problem === 'GONE' ? FileXIcon : LockIcon;
  return (
    <StatePanel
      icon={icon}
      tone={problem === 'PERSONAL_READ' || problem === 'EMPLOYEE_WRITE' ? 'warning' : 'neutral'}
      title={t(`prehire.review.read.${problem}.title`)}
      description={t(`prehire.review.read.${problem}.text`)}
      actions={back}
    />
  );
}

type Dialog = 'sendBack' | 'publish' | null;

function ReviewBody({
  draftId,
  review,
  onChange,
  onReload,
}: {
  draftId: string;
  review: PrehireReview;
  onChange: (review: PrehireReview) => void;
  onReload: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const mayWrite = permissions.can(PERMISSION.employeeWrite);
  const mayWritePersonal = permissions.can(PERMISSION.personalWrite);
  const [editing, setEditing] = useState<PrehireSection | null>(null);
  const [busy, setBusy] = useState<PrehireSection | null>(null);
  const [refusal, setRefusal] = useState<ReviewRefusal | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refused, setRefused] = useState<SpaceErrors>({});
  const [notice, setNotice] = useState<string | null>(null);
  const [dialog, setDialog] = useState<Dialog>(null);
  const messageRef = useRef<HTMLDivElement>(null);

  const { space } = review;
  const stale = needsReload(refusal);
  const acceptedCount = review.sections.filter((section) => section.accepted).length;
  const needsPersonal = publishNeedsPersonalWrite(review);
  const publishBlocked = needsPersonal && !mayWritePersonal;

  function say(next: ReviewRefusal | null, problem: ApiFailure | null) {
    setRefusal(next);
    setFailure(next ? null : problem);
    requestAnimationFrame(() => messageRef.current?.focus());
  }

  /** A dialog found the review moved meanwhile: it closes and the page offers to read it again. */
  function stopped(next: ReviewRefusal) {
    setDialog(null);
    say(next, null);
  }

  /** One decision on a section. `data` = HR's values (null = his as sent). */
  async function decide(section: PrehireSection, accepted: boolean, data: PrehireData | null, message: string) {
    if (busy) return;
    setBusy(section);
    setNotice(null);
    setRefusal(null);
    setFailure(null);
    setRefused({});
    const personal = data !== null && isPrivateSection(space.fields, section);
    const outcome = await callApi(() => prehireApi.decide(client, draftId, section, { version: space.version, accepted, data }));
    setBusy(null);
    if (outcome.ok) {
      onChange(outcome.data);
      setEditing(null);
      setNotice(message);
      return;
    }
    const fieldErrors = data !== null ? editServerErrors(outcome.failure) : {};
    if (Object.keys(fieldErrors).length > 0) {
      setRefused(fieldErrors);
      return;
    }
    say(reviewRefusal(outcome.failure, { personal }), outcome.failure);
  }

  /** HR's values of an edited section stay when only its acceptance changes. */
  const keptData = (section: PrehireSection) =>
    review.sections.find((one) => one.section === section)?.edited ? onlyCodes(review.reviewed, codesOf(space.fields, section)) : null;

  return (
    <div className="flex max-w-4xl flex-col gap-6">
      <section aria-labelledby="review-summary" className="flex flex-col gap-2 rounded-card border border-border bg-card p-4">
        <h2 id="review-summary" className="text-base font-semibold">
          {t('prehire.review.summary')}
        </h2>
        <dl className="grid grid-cols-1 gap-x-6 gap-y-1 text-sm sm:grid-cols-2">
          {space.submitted_at ? (
            <>
              <dt className="text-muted-foreground">{t('prehire.panel.submittedAt')}</dt>
              <dd>{dates.instant(space.submitted_at)}</dd>
            </>
          ) : null}
          {space.returned_at ? (
            <>
              <dt className="text-muted-foreground">{t('prehire.review.returnedAt')}</dt>
              <dd>{dates.instant(space.returned_at)}</dd>
            </>
          ) : null}
          <dt className="text-muted-foreground">{t('prehire.review.acceptedCount')}</dt>
          <dd>{t('prehire.review.acceptedOf', { n: acceptedCount, of: review.sections.length })}</dd>
        </dl>
        <p className="text-sm text-muted-foreground">{t('prehire.review.how')}</p>
      </section>

      <div ref={messageRef} tabIndex={-1} className="outline-none">
        {refusal ? (
          <InlineMessage tone={stale ? 'warning' : 'danger'} role="alert" className="flex flex-wrap items-center gap-3">
            <span className="flex-1">{t(`prehire.reviewRefusal.${refusal}`)}</span>
            {stale ? (
              <Button type="button" size="sm" variant="outline" onClick={onReload}>
                {t('prehire.review.reload')}
              </Button>
            ) : null}
          </InlineMessage>
        ) : failure ? (
          <SaveFailureMessage failure={failure} />
        ) : null}
      </div>
      <div role="status" aria-live="polite">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>

      {review.sections.map((decision) => {
        const { section } = decision;
        const fields = fieldsOf(space.fields, section);
        if (section !== 'PAPERS' && fields.length === 0) return null;
        const privateSection = isPrivateSection(space.fields, section);
        const mayEdit = mayWrite && section !== 'PAPERS' && (!privateSection || mayWritePersonal);
        const name = t(`prehire.section.${section}`);
        const off = busy !== null || stale;
        return (
          <section
            key={section}
            aria-labelledby={`review-${section}`}
            className={cn('flex flex-col gap-4 rounded-card border bg-card p-4', decision.accepted ? 'border-success-border' : 'border-border')}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 id={`review-${section}`} className="text-lg font-semibold">
                {name}
              </h2>
              <SectionLookBadge look={lookOf(decision)} />
            </div>
            {editing === section ? (
              <SectionEditor
                review={review}
                section={section}
                saving={busy === section}
                refused={refused}
                onCancel={() => {
                  setEditing(null);
                  setRefused({});
                }}
                onSave={(data) => void decide(section, true, data, t('prehire.review.done.edited', { section: name }))}
              />
            ) : (
              <>
                {section === 'PAPERS' ? <PapersPart papers={space.papers} errors={{}} readOnly /> : <SectionValues review={review} section={section} />}
                {mayWrite ? (
                  <div className="flex flex-wrap gap-2">
                    {decision.accepted ? (
                      <Button
                        type="button"
                        variant="outline"
                        disabled={off}
                        onClick={() => void decide(section, false, keptData(section), t('prehire.review.done.unaccepted', { section: name }))}
                      >
                        <UndoIcon aria-hidden="true" />
                        {t('prehire.review.unaccept')}
                        <span className="sr-only">: {name}</span>
                      </Button>
                    ) : (
                      <Button
                        type="button"
                        disabled={off}
                        onClick={() => void decide(section, true, keptData(section), t('prehire.review.done.accepted', { section: name }))}
                      >
                        <CheckIcon aria-hidden="true" />
                        {t(decision.edited ? 'prehire.review.acceptEdited' : 'prehire.review.accept')}
                        <span className="sr-only">: {name}</span>
                      </Button>
                    )}
                    {mayEdit ? (
                      <Button type="button" variant="outline" disabled={off} onClick={() => setEditing(section)}>
                        <PencilIcon aria-hidden="true" />
                        {t('prehire.review.edit')}
                        <span className="sr-only">: {name}</span>
                      </Button>
                    ) : null}
                    {decision.edited && mayEdit ? (
                      <Button
                        type="button"
                        variant="outline"
                        disabled={off}
                        onClick={() => void decide(section, decision.accepted, null, t('prehire.review.done.his', { section: name }))}
                      >
                        <Undo2Icon aria-hidden="true" />
                        {t('prehire.review.useHis')}
                        <span className="sr-only">: {name}</span>
                      </Button>
                    ) : null}
                  </div>
                ) : null}
                {mayWrite && privateSection && !mayWritePersonal ? (
                  <p className="text-xs text-muted-foreground">{t('prehire.review.editNeedsPersonal')}</p>
                ) : null}
              </>
            )}
          </section>
        );
      })}

      {mayWrite ? (
        <section aria-labelledby="review-finish" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
          <h2 id="review-finish" className="text-base font-semibold">
            {t('prehire.review.finishTitle')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('prehire.review.finishHint')}</p>
          {publishBlocked ? (
            <InlineMessage tone="warning">{t('prehire.reviewRefusal.PERSONAL_WRITE')}</InlineMessage>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button type="button" disabled={busy !== null || stale || editing !== null || publishBlocked} onClick={() => setDialog('publish')}>
              <UserCheckIcon aria-hidden="true" />
              {t('prehire.review.publish')}
            </Button>
            <Button type="button" variant="outline" disabled={busy !== null || stale || editing !== null} onClick={() => setDialog('sendBack')}>
              <SendIcon aria-hidden="true" />
              {t('prehire.review.sendBack')}
            </Button>
          </div>
        </section>
      ) : null}

      {dialog === 'sendBack' ? (
        <SendBackDialog
          draftId={draftId}
          review={review}
          onClose={() => setDialog(null)}
          onStale={stopped}
          onDone={() => navigate(PEOPLE_PATHS.draft(draftId), { replace: true })}
        />
      ) : dialog === 'publish' ? (
        <PublishDialog
          draftId={draftId}
          review={review}
          personal={needsPersonal}
          onClose={() => setDialog(null)}
          onStale={stopped}
          onDone={(employee) => navigate(PEOPLE_PATHS.employee(employee.id), { replace: true })}
        />
      ) : null}
    </div>
  );
}
