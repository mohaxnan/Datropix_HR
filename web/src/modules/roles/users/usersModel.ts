import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { OWNER_ROLE, type EffectivePermission, type RoleView } from '../rolesModel';

/** Contract shapes of the users screen (T-0093 part 3, `/v1/access/invites`, `…/deactivate|reactivate`). */
export type InviteView = Schemas['InviteView'];
export type InviteState = Schemas['InviteState'];

/** Server limits of `InviteCreateInput` (backend `identity::service::invites::validate`). */
export const MAX_INVITE_ROLES = 20;
export const EMAIL_MAX = 254;

/**
 * The address the way the server stores it (`normalized_email`): trimmed, lower case, ASCII only,
 * 3–254 characters, one `@`, a dotted domain, no spaces or control characters. Null = the server
 * would answer 400 `INVALID_EMAIL`, so the form says it before sending.
 */
export function normalizedEmail(raw: string): string | null {
  const email = raw.trim().toLowerCase();
  if (!/^[\x21-\x7e]+$/.test(email) || email.length < 3 || email.length > EMAIL_MAX) return null;
  const at = email.indexOf('@');
  if (at <= 0) return null;
  const domain = email.slice(at + 1);
  if (domain.includes('@') || !domain.includes('.') || domain.startsWith('.') || domain.endsWith('.')) return null;
  return email;
}

export interface InviteDraft {
  email: string;
  roleCodes: readonly string[];
}

/** Field → i18n key under `members.invite.error.` (checked before calling the server). */
export function validateInvite(draft: InviteDraft): Partial<Record<'email' | 'roles', string>> {
  const errors: Partial<Record<'email' | 'roles', string>> = {};
  if (!draft.email.trim()) errors.email = 'emailRequired';
  else if (!normalizedEmail(draft.email)) errors.email = 'emailInvalid';
  if (draft.roleCodes.length === 0) errors.roles = 'rolesRequired';
  else if (draft.roleCodes.length > MAX_INVITE_ROLES) errors.roles = 'rolesTooMany';
  return errors;
}

export function inviteBody(draft: InviteDraft): Schemas['InviteCreateInput'] {
  return { email: normalizedEmail(draft.email) ?? draft.email.trim(), role_codes: [...draft.roleCodes].sort() };
}

/** The caller's own effective permissions, by code (null = not known: the server still decides). */
export type MyGrants = ReadonlyMap<string, EffectivePermission> | null;

export function myGrantsOf(items: readonly EffectivePermission[] | null | undefined): MyGrants {
  return items ? new Map(items.map((item) => [item.code, item])) : null;
}

function heldCompanyWide(mine: NonNullable<MyGrants>, code: string): boolean {
  return mine.get(code)?.scopes.some((scope) => scope.kind === 'ALL') ?? false;
}

/**
 * The roles the caller may put in an invitation (spec T-0093 P3-D2, "grant ≤ own" at scope ALL): every
 * permission of the role must be one the caller holds over the whole company. `owner` is never offered
 * (the server answers 400 OWNER_NOT_INVITABLE: it is given after acceptance). While the caller's own
 * permissions are unknown, every other role is offered and the server's 403 says no.
 */
export function invitableRoles(roles: readonly RoleView[], mine: MyGrants): RoleView[] {
  return roles.filter(
    (role) => role.code !== OWNER_ROLE && (mine === null || role.permissions.every((code) => heldCompanyWide(mine, code))),
  );
}

/** Roles the caller may NOT hand out (shown as a note, so a missing role is not a mystery). */
export function hiddenRoleCount(roles: readonly RoleView[], mine: MyGrants): number {
  return roles.filter((role) => role.code !== OWNER_ROLE).length - invitableRoles(roles, mine).length;
}

/** Resend makes a new link; it is offered while the invitation is still open or only ran out. */
export function canResend(invite: Pick<InviteView, 'state'>): boolean {
  return invite.state === 'PENDING' || invite.state === 'EXPIRED';
}

/** Revoke stops a link that could still be used (an expired one can still be sent again, so it may be closed too). */
export function canRevoke(invite: Pick<InviteView, 'state'>): boolean {
  return invite.state === 'PENDING' || invite.state === 'EXPIRED';
}

/** Open invitations first (they need action), then the rest; newest first inside each (the server's order). */
export function sortInvites(invites: readonly InviteView[]): InviteView[] {
  const rank = (invite: InviteView) => (invite.state === 'PENDING' ? 0 : invite.state === 'EXPIRED' ? 1 : 2);
  return invites
    .map((invite, index) => ({ invite, index }))
    .sort((a, b) => rank(a.invite) - rank(b.invite) || a.index - b.index)
    .map(({ invite }) => invite);
}

/** A changed invitation replaces the old one in the list; a new one (resend / create) goes first. */
export function withInvite(invites: readonly InviteView[], changed: InviteView, replaces?: string): InviteView[] {
  const rest = invites.filter((invite) => invite.id !== changed.id);
  const updated = replaces
    ? rest.map((invite) => (invite.id === replaces && invite.state !== 'ACCEPTED' ? { ...invite, state: 'REVOKED' as const } : invite))
    : rest;
  return [changed, ...updated];
}

/** A new invitation revokes the open one to the same address (P3-D4): mirror it in the list without a reload. */
export function afterCreate(invites: readonly InviteView[], created: InviteView): InviteView[] {
  return [
    created,
    ...invites.map((invite) =>
      invite.email === created.email && invite.id !== created.id && (invite.state === 'PENDING' || invite.state === 'EXPIRED')
        ? { ...invite, state: 'REVOKED' as const }
        : invite,
    ),
  ];
}

/**
 * One clear sentence per refusal of the users screen (contract descriptions of `createInvite`,
 * `resendInvite`, `revokeInvite`, `deactivateUser`, `reactivateUser`). Returns a key under
 * `members.refusal.`, or null for the generic save failure.
 */
export function usersRefusal(failure: ApiFailure): string | null {
  const has = (field: string, code: string) => failure.details.some((detail) => detail.field === field && detail.code === code);
  if (has('membership_id', 'OWN_MEMBERSHIP')) return 'OWN_MEMBERSHIP';
  if (has('membership_id', 'LAST_OWNER')) return 'LAST_OWNER';
  if (has('state', 'INVITE_ACCEPTED')) return 'INVITE_ACCEPTED';
  if (has('state', 'INVITE_REVOKED')) return 'INVITE_REVOKED';
  if (has('role_codes', 'OWNER_NOT_INVITABLE')) return 'OWNER_NOT_INVITABLE';
  if (has('role_codes', 'UNKNOWN_ROLE') || has('role_codes', 'INVALID_VALUE')) return 'UNKNOWN_ROLE';
  if (has('role_codes', 'COUNT_OUT_OF_RANGE')) return 'ROLE_COUNT';
  if (has('email', 'INVALID_EMAIL')) return 'INVALID_EMAIL';
  if (failure.code === 'SERVICE_UNAVAILABLE') return 'IDENTITY_UNAVAILABLE';
  if (failure.kind === 'denied') return 'FORBIDDEN';
  if (failure.code === 'NOT_FOUND') return 'NOT_FOUND';
  return null;
}

/** Server 400 on a field of the invite form → that field's error key (under `members.invite.error.`). */
export function inviteFieldErrors(failure: ApiFailure): Partial<Record<'email' | 'roles', string>> {
  const errors: Partial<Record<'email' | 'roles', string>> = {};
  for (const detail of failure.details) {
    if (detail.field === 'email' && detail.code === 'INVALID_EMAIL') errors.email = 'emailInvalid';
    if (detail.field === 'role_codes' && detail.code === 'COUNT_OUT_OF_RANGE') errors.roles = 'rolesTooMany';
  }
  return errors;
}
