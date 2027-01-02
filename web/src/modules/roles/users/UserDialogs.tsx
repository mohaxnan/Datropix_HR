import { useState } from 'react';
import { LoadingState } from '@/components/states';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { RolesDialog } from '../RoleDialogs';
import type { RoleView } from '../rolesModel';
import { useRoleName } from '../rolesUi';
import { useRolesTranslation } from '../useRolesTranslation';
import { usersApi } from './usersApi';
import {
  type InviteDraft,
  type InviteView,
  type MyGrants,
  hiddenRoleCount,
  inviteBody,
  inviteFieldErrors,
  invitableRoles,
  usersRefusal,
  validateInvite,
} from './usersModel';

/** Keeps a Latin address / name whole and in its own direction inside an Arabic sentence. */
export function isolate(text: string): string {
  return `\u2068${text}\u2069`;
}

/** The refusal sentence the server's answer names, or null for the generic failure. */
function useRefusalText() {
  const { t } = useRolesTranslation();
  return (failure: ApiFailure | null): string | null => {
    if (!failure) return null;
    const key = usersRefusal(failure);
    return key ? t(`members.refusal.${key}`) : null;
  };
}

/** The roles of an invitation: only those the caller may hand out over the whole company, never the owner role (P3-D2). */
export function InviteRoles({
  roles,
  mine,
  chosen,
  error,
  onToggle,
}: {
  /** undefined = loading, null = the roles list is refused. */
  roles: readonly RoleView[] | null | undefined;
  mine: MyGrants;
  chosen: readonly string[];
  /** Key under `members.invite.error.` */
  error?: string;
  onToggle: (code: string, on: boolean) => void;
}) {
  const { t } = useRolesTranslation();
  const roleName = useRoleName();
  const offered = roles ? invitableRoles(roles, mine) : [];
  const hidden = roles ? hiddenRoleCount(roles, mine) : 0;
  return (
    <>
      {roles === undefined ? <LoadingState lines={3} label={t('members.invite.rolesLoading')} /> : null}
      {roles === null ? <InlineMessage tone="warning">{t('members.invite.rolesDenied')}</InlineMessage> : null}
      {roles && offered.length === 0 ? <InlineMessage tone="warning">{t('members.invite.noRoles')}</InlineMessage> : null}
      {roles && offered.length > 0 ? (
        <fieldset
          className="flex flex-col gap-2"
          aria-describedby={error ? 'invite-roles-error' : undefined}
        >
          <legend className="mb-1 text-sm font-medium">
            {t('members.invite.roles')}
            <span aria-hidden="true" className="text-danger-fg">
              {' '}*
            </span>
          </legend>
          {offered.map((role, index) => (
            <label key={role.code} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                className="size-4 accent-primary"
                checked={chosen.includes(role.code)}
                onChange={(event) => onToggle(role.code, event.target.checked)}
                aria-invalid={error && index === 0 ? true : undefined}
              />
              {roleName(role)}
            </label>
          ))}
          {error ? (
            <p id="invite-roles-error" className="text-xs font-medium text-danger-fg">
              {t(`members.invite.error.${error}`)}
            </p>
          ) : null}
          {hidden > 0 ? <p className="text-xs text-muted-foreground">{t('members.invite.hiddenRoles')}</p> : null}
        </fieldset>
      ) : null}
    </>
  );
}

type InviteErrors = Partial<Record<'email' | 'roles', string>>;

/**
 * «دعوة مستخدم» (ux/02 §2): an address and one or more roles. Only roles the caller may hand out over the
 * whole company are offered, never the owner role (P3-D2). Keycloak e-mails the link; the inviter never sees it.
 */
export function InviteDialog({
  roles,
  mine,
  onClose,
  onDone,
}: {
  /** undefined = loading, null = the roles list is refused. */
  roles: readonly RoleView[] | null | undefined;
  mine: MyGrants;
  onClose: () => void;
  onDone: (invite: InviteView) => void;
}) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const refusalText = useRefusalText();
  const [draft, setDraft] = useState<InviteDraft>({ email: '', roleCodes: [] });
  const [errors, setErrors] = useState<InviteErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const offered = roles ? invitableRoles(roles, mine) : [];

  function toggle(code: string, on: boolean) {
    setDraft((current) => ({
      ...current,
      roleCodes: on ? [...current.roleCodes, code] : current.roleCodes.filter((candidate) => candidate !== code),
    }));
  }

  async function submit(): Promise<boolean> {
    const found = validateInvite(draft);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => usersApi.createInvite(client, inviteBody(draft)));
    setSaving(false);
    if (!outcome.ok) {
      const fields = inviteFieldErrors(outcome.failure);
      setErrors(fields);
      setFailure(outcome.failure);
      return Object.keys(fields).length > 0;
    }
    onDone(outcome.data);
    return false;
  }

  const refusal = refusalText(failure);
  return (
    <RolesDialog
      title={t('members.invite.title')}
      description={t('members.invite.description')}
      saving={saving}
      failure={refusal ? null : failure}
      summary={refusal}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('members.invite.submit')}
      submitDisabled={!roles || offered.length === 0}
    >
      <Field label={t('members.invite.email')} required error={errors.email ? t(`members.invite.error.${errors.email}`) : undefined}>
        {(control) => (
          <Input
            {...control}
            // Text + email keyboard: our own check names the problem (the form is noValidate).
            type="text"
            dir="ltr"
            inputMode="email"
            autoComplete="off"
            spellCheck={false}
            maxLength={254}
            value={draft.email}
            onChange={(event) => setDraft((current) => ({ ...current, email: event.target.value }))}
          />
        )}
      </Field>
      <InviteRoles roles={roles} mine={mine} chosen={draft.roleCodes} error={errors.roles} onToggle={toggle} />
      <ul className="flex list-disc flex-col gap-1 ps-5 text-xs text-muted-foreground">
        <li>{t('members.invite.linkNote')}</li>
        <li>{t('members.invite.scopeNote')}</li>
      </ul>
    </RolesDialog>
  );
}

/** Confirm a deactivate / reactivate of one member (ux/02 §2 "Deactivate confirm"). */
export function MemberStatusDialog({
  action,
  membershipId,
  userLabel,
  company,
  onClose,
  onDone,
}: {
  action: 'deactivate' | 'reactivate';
  membershipId: string;
  userLabel: string;
  company: string;
  onClose: () => void;
  onDone: () => void;
}) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const refusalText = useRefusalText();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      action === 'deactivate' ? usersApi.deactivate(client, membershipId) : usersApi.reactivate(client, membershipId),
    );
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return false;
    }
    onDone();
    return false;
  }

  const refusal = refusalText(failure);
  return (
    <RolesDialog
      title={t(`members.${action}.title`, { user: isolate(userLabel) })}
      saving={saving}
      failure={refusal ? null : failure}
      summary={refusal}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`members.${action}.submit`)}
      submitVariant={action === 'deactivate' ? 'destructive' : 'default'}
    >
      <p className="text-sm">{t(`members.${action}.body`, { company: isolate(company) })}</p>
    </RolesDialog>
  );
}

/** Confirm a resend (new link, old one stops) or a revoke (link stops) of one invitation. */
export function InviteActionDialog({
  action,
  invite,
  onClose,
  onDone,
}: {
  action: 'resend' | 'revoke';
  invite: InviteView;
  onClose: () => void;
  onDone: (result: InviteView) => void;
}) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const refusalText = useRefusalText();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      action === 'resend' ? usersApi.resendInvite(client, invite.id) : usersApi.revokeInvite(client, invite.id),
    );
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return false;
    }
    onDone(outcome.data);
    return false;
  }

  const refusal = refusalText(failure);
  return (
    <RolesDialog
      title={t(`members.${action}.title`)}
      description={
        <bdi dir="ltr" className="break-all">
          {invite.email}
        </bdi>
      }
      saving={saving}
      failure={refusal ? null : failure}
      summary={refusal}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`members.${action}.submit`)}
      submitVariant={action === 'revoke' ? 'destructive' : 'default'}
    >
      <p className="text-sm">{t(`members.${action}.body`)}</p>
    </RolesDialog>
  );
}
