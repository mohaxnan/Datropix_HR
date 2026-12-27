import { useId, useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { type DraftField, stepOf } from '@/modules/people/drafts/draftModel';
import { fieldLabelKey } from '@/modules/people/EmployeeSections';
import { FormDialog } from '@/modules/people/FormDialog';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { Ltr, useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import type { Employee } from '@/modules/people/peopleTypes';
import { type PrehireReview, type PrehireSignIn, type PrehireSpace, prehireApi } from './prehireApi';
import { REASON_MAX, type ReviewRefusal, needsReload, publishDraftProblems, reviewRefusal, validateReason } from './reviewModel';

const textareaClasses =
  'min-h-28 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** A refusal in words; "load again" ones also tell the page to read the review again. */
function RefusalMessage({ refusal }: { refusal: ReviewRefusal | null }) {
  const { t } = usePeopleTranslation();
  return refusal ? (
    <InlineMessage tone="danger" role="alert">
      {t(`prehire.reviewRefusal.${refusal}`)}
    </InlineMessage>
  ) : null;
}

/** Splits a failure into a known sentence or the general save failure. */
function useFailure(personal: boolean) {
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const refusal = failure ? reviewRefusal(failure, { personal }) : null;
  return { failure, refusal, setFailure };
}

/**
 * The whole file goes back to the new hire with HR's reason: his space is open again, HR's acceptances and own values
 * are dropped, and he reads the reason (as written) while the file is with him.
 */
export function SendBackDialog({
  draftId,
  review,
  onClose,
  onDone,
  onStale,
}: {
  draftId: string;
  review: PrehireReview;
  onClose: () => void;
  onDone: (space: PrehireSpace) => void;
  /** The review moved meanwhile: the dialog closes and the page says so (and offers to read it again). */
  onStale: (refusal: ReviewRefusal) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const { failure, refusal, setFailure } = useFailure(false);
  const used = [...reason.trim()].length;
  const dropped = review.sections.some((section) => section.accepted || section.edited);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const problem = validateReason(reason);
    if (problem) {
      setError(`prehire.sendBack.error.${problem}`);
      return true;
    }
    setSaving(true);
    const outcome = await callApi(() => prehireApi.sendBack(client, draftId, review.space.version, reason.trim()));
    setSaving(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const field = outcome.failure.details.find((detail) => detail.field === 'reason');
    if (field) {
      setError(`prehire.sendBack.error.${field.code === 'TOO_LONG' ? 'TOO_LONG' : 'REQUIRED'}`);
      return true;
    }
    const known = reviewRefusal(outcome.failure, { personal: false });
    if (known && needsReload(known)) onStale(known);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('prehire.sendBack.title')}
      description={t('prehire.sendBack.description')}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={error !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('prehire.sendBack.confirm')}
    >
      <RefusalMessage refusal={refusal} />
      {dropped ? <InlineMessage tone="warning">{t('prehire.sendBack.dropped')}</InlineMessage> : null}
      <Field label={t('prehire.sendBack.reason')} hint={t('prehire.sendBack.hint', { used, max: REASON_MAX })} required error={error ? t(error) : undefined}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={5}
            maxLength={REASON_MAX}
            className={textareaClasses}
            value={reason}
            onChange={(event) => {
              setReason(event.target.value);
              setError(null);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}

/**
 * Publish: the draft becomes the employee with the accepted values, the rest of them go to his file, the accepted
 * papers move to it, and HR decides what happens to the sign-in he used (LINK / DROP). Nothing is preselected.
 */
export function PublishDialog({
  draftId,
  review,
  personal,
  onClose,
  onDone,
  onStale,
}: {
  draftId: string;
  review: PrehireReview;
  /** Publishing writes private data (`people.personal.write`). */
  personal: boolean;
  onClose: () => void;
  onDone: (employee: Employee) => void;
  onStale: (refusal: ReviewRefusal) => void;
}) {
  const { t } = usePeopleTranslation();
  const { locale } = useBilingual();
  const client = useApiClient();
  const id = useId();
  const status = useApiLoad(() => prehireApi.status(client, draftId), [client, draftId]);
  const email = status.state.status === 'ready' ? (status.state.data.invite?.email ?? null) : null;
  const [signIn, setSignIn] = useState<PrehireSignIn | null>(null);
  const [missing, setMissing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [draftProblems, setDraftProblems] = useState<Partial<Record<DraftField, string>>>({});
  const { failure, refusal, setFailure } = useFailure(personal);

  const list = new Intl.ListFormat(locale, { type: 'conjunction' });
  const names = (accepted: boolean) =>
    list.format(review.sections.filter((section) => section.accepted === accepted).map((section) => t(`prehire.section.${section.section}`)));
  const anyAccepted = review.sections.some((section) => section.accepted);
  const anyLeft = review.sections.some((section) => !section.accepted);
  const papersAccepted = review.sections.some((section) => section.section === 'PAPERS' && section.accepted);

  async function submit(): Promise<boolean> {
    setFailure(null);
    setDraftProblems({});
    if (!signIn) {
      setMissing(true);
      return true;
    }
    setSaving(true);
    const outcome = await callApi(() =>
      prehireApi.publish(client, draftId, { version: review.space.version, draft_version: review.draft_version, sign_in: signIn }),
    );
    setSaving(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const known = reviewRefusal(outcome.failure, { personal });
    if (known && needsReload(known)) {
      onStale(known);
      return false;
    }
    const named = known ? {} : publishDraftProblems(outcome.failure);
    if (Object.keys(named).length > 0) setDraftProblems(named);
    else setFailure(outcome.failure);
    return false;
  }

  const problems = Object.entries(draftProblems) as Array<[DraftField, string]>;
  return (
    <FormDialog
      title={t('prehire.publish.title')}
      description={t('prehire.publish.description')}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={missing}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('prehire.publish.confirm')}
    >
      <RefusalMessage refusal={refusal} />
      {problems.length > 0 ? (
        <InlineMessage tone="danger" role="alert" className="flex flex-col gap-2">
          <p>{t('prehire.publish.draftMissing')}</p>
          <ul className="list-disc ps-5">
            {problems.map(([field, key]) => (
              <li key={field}>
                {field === 'with_contract' ? t('draft.contractLabel') : t(fieldLabelKey(field))} ({t(`draft.step.${stepOf(field)}`)}): {t(key)}
              </li>
            ))}
          </ul>
          <Link href={PEOPLE_PATHS.draft(draftId)} className="underline">
            {t('prehire.publish.openDraft')}
          </Link>
        </InlineMessage>
      ) : null}
      <dl className="flex flex-col gap-2 text-sm">
        <div>
          <dt className="font-medium">{t('prehire.publish.written')}</dt>
          <dd className="text-muted-foreground">{anyAccepted ? names(true) : t('prehire.publish.writtenNone')}</dd>
        </div>
        {anyLeft ? (
          <div>
            <dt className="font-medium">{t('prehire.publish.leftOut')}</dt>
            <dd className="text-muted-foreground">{names(false)}</dd>
          </div>
        ) : null}
      </dl>
      {!anyAccepted ? <InlineMessage tone="warning">{t('prehire.publish.noneAccepted')}</InlineMessage> : null}
      <ul className="flex list-disc flex-col gap-1 ps-5 text-sm text-muted-foreground">
        <li>{t('prehire.publish.emptyKeeps')}</li>
        {papersAccepted ? <li>{t('prehire.publish.papersMove')}</li> : null}
        <li>{t('prehire.publish.once')}</li>
      </ul>
      <fieldset className="flex flex-col gap-2" aria-describedby={missing ? `${id}-missing` : undefined}>
        <legend className="mb-1 text-sm font-medium">
          {t('prehire.publish.signIn')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        {email ? (
          <p className="text-xs text-muted-foreground">
            {t('prehire.publish.signedInWith')} <Ltr>{email}</Ltr>
          </p>
        ) : null}
        {(['LINK', 'DROP'] as const).map((choice) => (
          <label key={choice} className="inline-flex min-h-(--control-height) items-start gap-2 text-sm">
            <input
              type="radio"
              name="sign_in"
              value={choice}
              checked={signIn === choice}
              aria-invalid={missing ? true : undefined}
              onChange={() => {
                setSignIn(choice);
                setMissing(false);
              }}
              className="mt-0.5 size-4 accent-primary"
            />
            <span className="flex flex-col">
              <span>{t(`prehire.publish.choice.${choice}.title`)}</span>
              <span className="text-xs text-muted-foreground">{t(`prehire.publish.choice.${choice}.text`)}</span>
            </span>
          </label>
        ))}
        {missing ? (
          <p id={`${id}-missing`} className="text-xs font-medium text-danger-fg">
            {t('prehire.publish.chooseSignIn')}
          </p>
        ) : null}
      </fieldset>
    </FormDialog>
  );
}
