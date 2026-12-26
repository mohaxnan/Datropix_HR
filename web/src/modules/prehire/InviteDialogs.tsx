import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/people/FormDialog';
import { Ltr } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { PREHIRE_PATHS } from './paths';
import { type PrehireInviteResponse, type PrehireSection, type PrehireStatusResponse, prehireApi } from './prehireApi';
import { type InviteValues, PREHIRE_SECTIONS, inviteRefusal, inviteValues, offeredSections, validateInvite } from './prehireModel';

/** The refusal sentence, or the general save failure when the server said something else. */
function useRefusal() {
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const known = failure ? inviteRefusal(failure) : null;
  return { failure: known ? null : failure, refusal: known, setFailure };
}

function Refusal({ refusal }: { refusal: string | null }) {
  const { t } = usePeopleTranslation();
  return refusal ? (
    <InlineMessage tone="danger" role="alert">
      {t(`prehire.refusal.${refusal}`)}
    </InlineMessage>
  ) : null;
}

/**
 * Send the draft to the new hire, or (before he joined) change the address or the parts: the open link is replaced.
 * Only the parts the company's form has something in can be chosen (PAPERS needs papers on its list).
 */
export function InviteDialog({
  draftId,
  status,
  onClose,
  onSent,
}: {
  draftId: string;
  status: PrehireStatusResponse;
  onClose: () => void;
  onSent: (next: PrehireInviteResponse) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const form = useApiLoad(() => prehireApi.form(client), [client]);
  const changing = status.space?.status === 'OPEN';
  return (
    <InviteForm
      key={form.state.status}
      title={t(changing ? 'prehire.invite.changeTitle' : 'prehire.invite.title')}
      loading={form.state.status === 'loading'}
      offered={form.state.status === 'ready' ? offeredSections(form.state.data) : null}
      initial={inviteValues(status, form.state.status === 'ready' ? form.state.data : null)}
      changing={changing}
      onClose={onClose}
      send={(values) => prehireApi.invite(client, draftId, values.email.trim(), values.sections)}
      onSent={onSent}
    />
  );
}

function InviteForm({
  title,
  loading,
  offered,
  initial,
  changing,
  onClose,
  send,
  onSent,
}: {
  title: string;
  loading: boolean;
  /** null = the company's form could not be read: every part is offered and the server decides. */
  offered: PrehireSection[] | null;
  initial: InviteValues;
  changing: boolean;
  onClose: () => void;
  send: (values: InviteValues) => Promise<ClientResult<PrehireInviteResponse>>;
  onSent: (next: PrehireInviteResponse) => void;
}) {
  const { t } = usePeopleTranslation();
  const id = useId();
  const [values, setValues] = useState<InviteValues>(() => ({
    ...initial,
    sections: offered ? initial.sections.filter((section) => offered.includes(section)) : initial.sections,
  }));
  const [errors, setErrors] = useState<Partial<Record<'email' | 'sections', string>>>({});
  const [saving, setSaving] = useState(false);
  const { failure, refusal, setFailure } = useRefusal();

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateInvite(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => send(values));
    setSaving(false);
    if (outcome.ok) {
      onSent(outcome.data);
      return false;
    }
    setFailure(outcome.failure);
    if (inviteRefusal(outcome.failure) === 'INVALID_EMAIL') {
      setErrors({ email: 'people:prehire.invite.error.email' });
      return true;
    }
    return false;
  }

  const toggle = (section: PrehireSection, on: boolean) =>
    setValues((previous) => ({
      ...previous,
      sections: PREHIRE_SECTIONS.filter((one) => (one === section ? on : previous.sections.includes(one))),
    }));
  const sectionsError = errors.sections ? t(errors.sections) : undefined;

  return (
    <FormDialog
      title={title}
      description={t(changing ? 'prehire.invite.changeDescription' : 'prehire.invite.description')}
      saving={saving || loading}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('prehire.invite.send')}
    >
      <Refusal refusal={refusal} />
      {loading ? (
        <LoadingState lines={3} />
      ) : (
        <>
          <Field label={t('prehire.invite.email')} hint={t('prehire.invite.emailHint')} required error={errors.email ? t(errors.email) : undefined}>
            {(control) => (
              <Input
                {...control}
                name="email"
                type="text"
                inputMode="email"
                dir="ltr"
                autoComplete="off"
                value={values.email}
                onChange={(event) => {
                  const email = event.target.value;
                  setValues((previous) => ({ ...previous, email }));
                  setErrors((previous) => ({ ...previous, email: undefined }));
                }}
              />
            )}
          </Field>
          <fieldset className="flex flex-col gap-2" aria-describedby={`${id}-hint${sectionsError ? ` ${id}-error` : ''}`}>
            <legend className="mb-1 text-sm font-medium">
              {t('prehire.invite.sections')}
              <span aria-hidden="true" className="text-danger-fg">
                {' '}*
              </span>
            </legend>
            {PREHIRE_SECTIONS.map((section) => {
              const available = !offered || offered.includes(section);
              return (
                <label key={section} className="inline-flex min-h-(--control-height) items-start gap-2 text-sm">
                  <input
                    type="checkbox"
                    name="sections"
                    value={section}
                    disabled={!available}
                    checked={values.sections.includes(section)}
                    aria-invalid={sectionsError ? true : undefined}
                    onChange={(event) => {
                      toggle(section, event.target.checked);
                      setErrors((previous) => ({ ...previous, sections: undefined }));
                    }}
                    className="mt-0.5 size-4 accent-primary"
                  />
                  <span className="flex flex-col">
                    <span className={available ? undefined : 'text-muted-foreground'}>{t(`prehire.section.${section}`)}</span>
                    <span className="text-xs text-muted-foreground">
                      {available ? t(`prehire.sectionHint.${section}`) : t(section === 'PAPERS' ? 'prehire.invite.noPapers' : 'prehire.invite.noFields')}
                    </span>
                  </span>
                </label>
              );
            })}
            <p id={`${id}-hint`} className="text-xs text-muted-foreground">
              {t('prehire.invite.sectionsHint')}{' '}
              <Link href={PREHIRE_PATHS.form} target="_blank" className="underline">
                {t('prehire.invite.formLink')}
              </Link>
            </p>
            {sectionsError ? (
              <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
                {sectionsError}
              </p>
            ) : null}
          </fieldset>
        </>
      )}
    </FormDialog>
  );
}

/** A new link to the same address; the one he has stops working. */
export function ResendDialog({
  draftId,
  email,
  onClose,
  onDone,
}: {
  draftId: string;
  email: string;
  onClose: () => void;
  onDone: (next: PrehireInviteResponse) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  return (
    <ConfirmDialog
      title={t('prehire.resend.title')}
      description={
        <>
          {t('prehire.resend.text')} <Ltr>{email}</Ltr>
        </>
      }
      submitLabel={t('prehire.resend.confirm')}
      send={() => prehireApi.resend(client, draftId)}
      onClose={onClose}
      onDone={onDone}
    />
  );
}

/** Closes his access now; what he entered stays for HR. */
export function CancelDialog({
  draftId,
  joined,
  onClose,
  onDone,
}: {
  draftId: string;
  joined: boolean;
  onClose: () => void;
  onDone: (next: PrehireInviteResponse) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  return (
    <ConfirmDialog
      title={t('prehire.cancelInvite.title')}
      description={t(joined ? 'prehire.cancelInvite.textJoined' : 'prehire.cancelInvite.text')}
      submitLabel={t('prehire.cancelInvite.confirm')}
      cancelLabel={t('prehire.cancelInvite.keep')}
      destructive
      send={() => prehireApi.cancel(client, draftId)}
      onClose={onClose}
      onDone={onDone}
    />
  );
}

function ConfirmDialog({
  title,
  description,
  submitLabel,
  cancelLabel,
  destructive = false,
  send,
  onClose,
  onDone,
}: {
  title: string;
  description: ReactNode;
  submitLabel: string;
  cancelLabel?: string;
  destructive?: boolean;
  send: () => Promise<ClientResult<PrehireInviteResponse>>;
  onClose: () => void;
  onDone: (next: PrehireInviteResponse) => void;
}) {
  const [saving, setSaving] = useState(false);
  const { failure, refusal, setFailure } = useRefusal();
  async function submit() {
    setFailure(null);
    setSaving(true);
    const outcome = await callApi(send);
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={title}
      description={description}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={submitLabel}
      submitVariant={destructive ? 'destructive' : 'default'}
      cancelLabel={cancelLabel}
    >
      <Refusal refusal={refusal} />
    </FormDialog>
  );
}
