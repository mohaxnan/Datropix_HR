import type { ChangeEvent } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { shortRef } from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import type { Member, RoleView } from './approvalsTypes';
import { usePersonLabel, usePick, useRoleName, useRoleNamesFor } from './approvalsUi';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/**
 * Users and roles for the pickers (access module). Either list may be refused (403: reading users
 * needs `platform.user.read`) — then the picker becomes a text box for the reference / code, and
 * the server still checks what is sent.
 */
export function useDirectory() {
  const client = useApiClient();
  const users = useApiLoad(() => approvalsApi.listUsers(client), [client]);
  const roles = useApiLoad(() => approvalsApi.listRoles(client), [client]);
  return {
    members: users.state.status === 'ready' ? users.state.data.items : users.state.status === 'failed' ? null : undefined,
    roles: roles.state.status === 'ready' ? roles.state.data.roles : roles.state.status === 'failed' ? null : undefined,
  };
}

/** `undefined` = still loading, `null` = could not load (type it instead). */
export type Loaded<T> = readonly T[] | null | undefined;

export function MemberField({
  label,
  value,
  onChange,
  members,
  error,
  hint,
  required,
  name,
  allowEmpty,
  exclude,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  members: Loaded<Member>;
  error?: string;
  hint?: string;
  required?: boolean;
  name: string;
  /** Show an empty first choice (optional field). */
  allowEmpty?: boolean;
  /** Membership to leave out (yourself, for a delegation). */
  exclude?: string | null;
}) {
  const { t } = useApprovalsTranslation();
  const person = usePersonLabel();
  const roleName = useRoleName(useRoleNamesFor((members ?? []).flatMap((member) => member.roles.map((role) => role.role_code))));
  const change = (event: ChangeEvent<HTMLInputElement | HTMLSelectElement>) => onChange(event.target.value);
  if (members === null) {
    return (
      <Field label={label} hint={hint ? `${hint} ${t('picker.memberManualHint')}` : t('picker.memberManualHint')} error={error} required={required}>
        {(control) => <Input {...control} name={name} dir="ltr" autoComplete="off" value={value} onChange={change} />}
      </Field>
    );
  }
  const options = (members ?? []).filter((member) => member.status === 'ACTIVE' && member.membership_id !== exclude);
  return (
    <Field label={label} hint={hint} error={error} required={required}>
      {(control) => (
        <Select {...control} name={name} value={value} onChange={change} disabled={members === undefined}>
          <option value="">{allowEmpty ? '' : t('picker.member')}</option>
          {options.map((member) => {
            const roles = [...new Set(member.roles.map((role) => roleName(role.role_code)))].join(t('fact.separator'));
            // A name and employee number when the user is an employee (T-0141, UAT L5); else a short reference.
            const name = member.employee ? person(member.employee) : null;
            const ref = shortRef(member.membership_id);
            const label = name
              ? roles
                ? t('picker.personRoles', { name, roles })
                : name
              : roles
                ? t('picker.memberRoles', { ref, roles })
                : t('picker.memberNoRoles', { ref });
            return (
              <option key={member.membership_id} value={member.membership_id}>
                {label}
              </option>
            );
          })}
          {/* A stored value that is not in the list (suspended user…) stays selectable. */}
          {value && !options.some((member) => member.membership_id === value) ? (
            <option value={value}>{t('picker.memberNoRoles', { ref: shortRef(value) })}</option>
          ) : null}
        </Select>
      )}
    </Field>
  );
}

export function RoleField({
  value,
  onChange,
  roles,
  error,
  name,
}: {
  value: string;
  onChange: (value: string) => void;
  roles: Loaded<RoleView>;
  error?: string;
  name: string;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const change = (event: ChangeEvent<HTMLInputElement | HTMLSelectElement>) => onChange(event.target.value);
  if (roles === null) {
    return (
      <Field label={t('picker.roleManual')} hint={t('picker.roleManualHint')} error={error} required>
        {(control) => <Input {...control} name={name} dir="ltr" autoComplete="off" value={value} onChange={change} />}
      </Field>
    );
  }
  return (
    <Field label={t('actor.ROLE')} error={error} required>
      {(control) => (
        <Select {...control} name={name} value={value} onChange={change} disabled={roles === undefined}>
          <option value="">{t('picker.role')}</option>
          {(roles ?? []).map((role) => (
            <option key={role.code} value={role.code}>
              {pick(role.name_ar, role.name_en)}
            </option>
          ))}
          {value && !(roles ?? []).some((role) => role.code === value) ? <option value={value}>{value}</option> : null}
        </Select>
      )}
    </Field>
  );
}
