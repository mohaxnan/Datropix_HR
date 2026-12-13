import { useEffect, useMemo, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { RolesDialog } from './RoleDialogs';
import { rolesApi } from './rolesApi';
import {
  type Member,
  OWNER_ROLE,
  type RoleAssignment,
  type RoleView,
  SCOPE_KINDS,
  type ScopeDraft,
  type ScopeKind,
  defaultScopeFor,
  scopeBody,
  shortRef,
  validateScope,
} from './rolesModel';
import { type OrgNames, usePermissionLabel, usePersonLabel, usePick, useRoleName } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

const PREVIEW_SHOWN = 5;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

type Errors = Partial<Record<'user' | 'role' | 'scope' | 'legalEntityId' | 'orgUnitId', string>>;

/**
 * Assign a role, or change the reach of a role a user holds (spec 06 §5). Change of reach is ONE call
 * (`PUT …/roles/{role_code}`, atomic). The preview line comes from the dry-run endpoint, never from
 * a client-side guess. Either the user or the role may be fixed by where the dialog was opened from.
 */
export function AssignRoleDialog({
  mode,
  membershipId,
  role,
  existing,
  members,
  roles,
  names,
  onClose,
  onDone,
}: {
  mode: 'assign' | 'change';
  /** Fixed user (opened from a user page / a role's user row). */
  membershipId?: string;
  /** Fixed role (opened from a role page). */
  role?: RoleView;
  /** The current assignment, for a change of reach. */
  existing?: RoleAssignment;
  /** Users to pick from: undefined = loading, null = refused (type the id). */
  members?: readonly Member[] | null;
  /** Roles to pick from (when the role is not fixed). */
  roles?: readonly RoleView[] | null;
  names: OrgNames;
  onClose: () => void;
  onDone: (assignment: RoleAssignment) => void;
}) {
  const person = usePersonLabel();
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const roleName = useRoleName();
  const pick = usePick();
  const label = usePermissionLabel();
  const [user, setUser] = useState(membershipId ?? '');
  const [roleCode, setRoleCode] = useState(role?.code ?? existing?.role_code ?? '');
  const [draft, setDraft] = useState<ScopeDraft>(() => ({
    scope: existing?.scope ?? defaultScopeFor(role?.code ?? existing?.role_code ?? ''),
    legalEntityId: existing?.legal_entity_id ?? '',
    orgUnitId: existing?.org_unit_id ?? '',
  }));
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [preview, setPreview] = useState<
    { status: 'idle' } | { status: 'loading' } | { status: 'failed' } | { status: 'ready'; counts: Array<{ code: string; people: number | null }> }
  >({ status: 'idle' });
  const [showAll, setShowAll] = useState(false);

  const roleView = role ?? roles?.find((candidate) => candidate.code === roleCode);
  const title =
    mode === 'change'
      ? t('assign.titleChange', { role: roleView ? roleName(roleView) : roleCode })
      : role
        ? t('assign.titleAssignTo', { role: roleName(role) })
        : t('assign.titleAssign');

  // The preview needs a complete, valid input: user, role and the reach's entity / unit.
  const previewKey = useMemo(() => {
    if (!UUID.test(user.trim()) || !roleCode) return null;
    if (Object.keys(validateScope(draft, roleCode)).length > 0) return null;
    return JSON.stringify({ user: user.trim(), roleCode, ...scopeBody(draft) });
  }, [user, roleCode, draft]);

  useEffect(() => {
    if (!previewKey) {
      setPreview({ status: 'idle' });
      return;
    }
    let active = true;
    setPreview({ status: 'loading' });
    const { user: id, roleCode: code, ...scope } = JSON.parse(previewKey) as { user: string; roleCode: string } & ReturnType<typeof scopeBody>;
    // Debounced: typing an id or switching reach quickly sends one request.
    const timer = window.setTimeout(() => {
      void callApi(() => rolesApi.preview(client, id, { role_code: code, ...scope })).then((outcome) => {
        if (!active) return;
        setPreview(outcome.ok ? { status: 'ready', counts: outcome.data.counts } : { status: 'failed' });
      });
    }, 250);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, previewKey]);

  function setScope(scope: ScopeKind) {
    setDraft((current) => ({ ...current, scope }));
  }

  function chooseRole(code: string) {
    setRoleCode(code);
    // A new role starts at its usual reach (spec 06 §5 default).
    if (mode === 'assign') setDraft((current) => ({ ...current, scope: defaultScopeFor(code) }));
  }

  async function submit(): Promise<boolean> {
    const found: Errors = { ...validateScope(draft, roleCode) };
    if (!UUID.test(user.trim())) found.user = 'assign.errorUser';
    if (!roleCode) found.role = 'assign.errorRole';
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const id = user.trim().toLowerCase();
    const outcome = await callApi(() =>
      mode === 'change'
        ? rolesApi.changeScope(client, id, roleCode, scopeBody(draft))
        : rolesApi.assign(client, id, { role_code: roleCode, ...scopeBody(draft) }),
    );
    setSaving(false);
    if (!outcome.ok) {
      // UNKNOWN legal entity / org unit → inline on the field (spec 06 §5).
      const fieldErrors: Errors = {};
      for (const detail of outcome.failure.details) {
        if (detail.field === 'legal_entity_id') fieldErrors.legalEntityId = `refusal.UNKNOWN_ENTITY`;
        if (detail.field === 'org_unit_id') fieldErrors.orgUnitId = `refusal.UNKNOWN_UNIT`;
      }
      setErrors(fieldErrors);
      setFailure(outcome.failure);
      return Object.keys(fieldErrors).length > 0;
    }
    onDone(outcome.data);
    return false;
  }

  const counts = preview.status === 'ready' ? preview.counts : [];
  const shownCounts = showAll ? counts : counts.slice(0, PREVIEW_SHOWN);
  const scopeError = errors.scope ? t(`assign.error.${errors.scope}`) : undefined;

  return (
    <RolesDialog
      title={title}
      saving={saving}
      failure={failure}
      summary={Object.keys(errors).length > 0 && !failure ? t('create.summary') : null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={mode === 'change' ? t('assign.submitChange') : t('assign.submitAssign')}
      wide
    >
      {membershipId ? null : members === null ? (
        <Field label={t('assign.user')} hint={t('assign.userManualHint')} error={errors.user ? t(errors.user) : undefined} required>
          {(control) => (
            <Input {...control} name="membership_id" dir="ltr" autoComplete="off" value={user} onChange={(event) => setUser(event.target.value)} />
          )}
        </Field>
      ) : (
        <Field label={t('assign.user')} error={errors.user ? t(errors.user) : undefined} required>
          {(control) => (
            <Select {...control} name="membership_id" value={user} disabled={members === undefined} onChange={(event) => setUser(event.target.value)}>
              <option value="">{t('assign.userPick')}</option>
              {(members ?? [])
                .filter((member) => member.status === 'ACTIVE' && !member.roles.some((held) => held.role_code === roleCode))
                .map((member) => (
                  <option key={member.membership_id} value={member.membership_id}>
                    {member.employee ? person(member.employee) : t('common.member', { ref: shortRef(member.membership_id) })}
                  </option>
                ))}
            </Select>
          )}
        </Field>
      )}

      {role || mode === 'change' ? null : (
        <Field label={t('assign.role')} error={errors.role ? t(errors.role) : undefined} required>
          {(control) => (
            <Select {...control} name="role_code" value={roleCode} disabled={roles === undefined} onChange={(event) => chooseRole(event.target.value)}>
              <option value="">{t('assign.rolePick')}</option>
              {(roles ?? []).map((candidate) => (
                <option key={candidate.code} value={candidate.code}>
                  {roleName(candidate)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}

      <fieldset className="flex flex-col gap-1" aria-describedby={scopeError ? 'assign-scope-error' : undefined}>
        <legend className="mb-1 text-sm font-medium">{t('assign.reach')}</legend>
        {SCOPE_KINDS.map((scope) => {
          // The owner role exists only company-wide (400 OWNER_REQUIRES_ALL): no other choice is offered.
          const refused = roleCode === OWNER_ROLE && scope !== 'ALL';
          return (
            <label key={scope} className="inline-flex min-h-(--control-height) items-center gap-2 text-sm aria-disabled:opacity-60" aria-disabled={refused || undefined}>
              <input
                type="radio"
                name="scope"
                value={scope}
                checked={draft.scope === scope}
                disabled={refused}
                onChange={() => setScope(scope)}
                className="size-4 accent-primary"
              />
              {t(`assign.scope.${scope}`)}
            </label>
          );
        })}
        {scopeError ? (
          <p id="assign-scope-error" className="text-xs font-medium text-danger-fg">
            {scopeError}
          </p>
        ) : null}
      </fieldset>

      {draft.scope === 'LEGAL_ENTITY' ? (
        <RefField
          label={t('assign.entity')}
          pickLabel={t('assign.entityPick')}
          items={names.entities}
          value={draft.legalEntityId}
          error={errors.legalEntityId ? t(errors.legalEntityId.startsWith('refusal.') ? errors.legalEntityId : `assign.error.${errors.legalEntityId}`) : undefined}
          onChange={(value) => setDraft((current) => ({ ...current, legalEntityId: value }))}
          name="legal_entity_id"
          pick={pick}
        />
      ) : null}
      {draft.scope === 'ORG_UNIT' ? (
        <RefField
          label={t('assign.unit')}
          pickLabel={t('assign.unitPick')}
          items={names.units}
          value={draft.orgUnitId}
          error={errors.orgUnitId ? t(errors.orgUnitId.startsWith('refusal.') ? errors.orgUnitId : `assign.error.${errors.orgUnitId}`) : undefined}
          onChange={(value) => setDraft((current) => ({ ...current, orgUnitId: value }))}
          name="org_unit_id"
          pick={pick}
        />
      ) : null}

      <div role="status" aria-live="polite" className="flex flex-col gap-2 rounded-input border border-border bg-muted px-4 py-3 text-sm">
        {preview.status === 'loading' ? <p>{t('assign.previewLoading')}</p> : null}
        {preview.status === 'failed' ? <p>{t('assign.previewFailed')}</p> : null}
        {preview.status === 'ready' && counts.length === 0 ? <p>{t('assign.previewEmpty')}</p> : null}
        {preview.status === 'ready' && counts.length > 0 ? (
          <>
            <p className="font-medium">{t('assign.previewTitle')}</p>
            <ul className="flex list-disc flex-col gap-1 ps-5">
              {shownCounts.map((count) => (
                <li key={count.code}>
                  {count.people === null
                    ? t('assign.previewFlat', { permission: label(count.code) })
                    : t('assign.previewPeople', { permission: label(count.code), n: count.people })}
                </li>
              ))}
            </ul>
            {counts.length > PREVIEW_SHOWN && !showAll ? (
              <div>
                <Button type="button" size="sm" variant="ghost" onClick={() => setShowAll(true)}>
                  {t('assign.previewMore', { n: counts.length })}
                </Button>
              </div>
            ) : null}
          </>
        ) : null}
      </div>
    </RolesDialog>
  );
}

/** Entity / unit picker; when the list is refused, an id text box (the server still checks it). */
function RefField({
  label,
  pickLabel,
  items,
  value,
  error,
  onChange,
  name,
  pick,
}: {
  label: string;
  pickLabel: string;
  items: ReadonlyArray<{ id: string; name_ar: string; name_en: string }> | null | undefined;
  value: string;
  error?: string;
  onChange: (value: string) => void;
  name: string;
  pick: (ar: string, en: string) => string;
}) {
  const { t } = useRolesTranslation();
  if (items === null) {
    return (
      <Field label={label} hint={t('assign.listFailed')} error={error} required>
        {(control) => <Input {...control} name={name} dir="ltr" autoComplete="off" value={value} onChange={(event) => onChange(event.target.value)} />}
      </Field>
    );
  }
  return (
    <Field label={label} error={error} required>
      {(control) => (
        <Select {...control} name={name} value={value} disabled={items === undefined} onChange={(event) => onChange(event.target.value)}>
          <option value="">{pickLabel}</option>
          {(items ?? []).map((item) => (
            <option key={item.id} value={item.id}>
              {pick(item.name_ar, item.name_en)}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}
