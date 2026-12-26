import type { Schemas, operations } from '@datropix/api-client';
import { todayCivilDate } from '@datropix/date-utils';

export type AuditEvent = Schemas['AuditEventView'];
export type AuditQuery = NonNullable<operations['listAuditEvents']['parameters']['query']>;

/** Actions and record types the backend writes today (T-0092); new ones still show, as their code. */
export const KNOWN_ACTIONS = [
  'tenancy.company_profile.update',
  'tenancy.legal_entity.create',
  'tenancy.legal_entity.update',
  'tenancy.setting.update',
  'security_alert.role.change',
  'security_alert.setting.update',
  // Roles and permissions (T-0145, backend access::change_log).
  'access.role.create',
  'access.role.update',
  'access.role.grants_update',
  'access.role.restore_defaults',
  'access.role.delete',
  'access.system_role.sync',
  'access.role_assignment.create',
  'access.role_assignment.update',
  'access.role_assignment.delete',
  'access.lookup.export',
  'security_alert.role.sensitive_grant',
  'security_alert.role.denied',
  'security_alert.role_assignment.create',
  'security_alert.role_assignment.update',
  'security_alert.role_assignment.delete',
  'security_alert.role_assignment.denied',
  // Invitations and deactivate / reactivate (T-0093 part 3, backend identity::service::invites + access::change_log).
  'identity.invite.create',
  'identity.invite.resend',
  'identity.invite.revoke',
  'identity.invite.accept',
  'access.membership.deactivate',
  'access.membership.reactivate',
  'security_alert.user_invite.create',
  'security_alert.user_invite.resend',
  'security_alert.membership.deactivate',
  'security_alert.membership.reactivate',
] as const;
export const KNOWN_ENTITY_TYPES = [
  'company_profile',
  'legal_entity',
  'tenant_setting',
  'role',
  'membership_role',
  'permission',
  'user_invite',
  'user_membership',
] as const;

/**
 * Company time zone for date filters: Saudi time (UTC+3, no DST) until the screen reads the
 * `general.timezone` setting (follow-up with T-0096 part B, when settings are loaded app-wide).
 */
export const FILTER_UTC_OFFSET = '+03:00';

/** Default range: the last 7 days, today included (ux/02 §5). */
export const DEFAULT_RANGE_DAYS = 7;

export interface AuditFilters {
  actor: string;
  entityType: string;
  action: string;
  /** Civil dates `YYYY-MM-DD` (inclusive both ends on screen). */
  from: string;
  to: string;
}

export function addDays(civilDate: string, days: number): string {
  const date = new Date(`${civilDate}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() + days);
  return date.toISOString().slice(0, 10);
}

export function defaultFilters(today: string = todayCivilDate()): AuditFilters {
  return { actor: '', entityType: '', action: '', from: addDays(today, -(DEFAULT_RANGE_DAYS - 1)), to: today };
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Field → i18n key of the problem (under `audit.`). */
export function validateFilters(filters: AuditFilters): Partial<Record<keyof AuditFilters, string>> {
  const errors: Partial<Record<keyof AuditFilters, string>> = {};
  if (filters.actor.trim() && !UUID.test(filters.actor.trim())) errors.actor = 'invalid_uuid';
  if (filters.from && filters.to && filters.to < filters.from) errors.to = 'to_before_from';
  return errors;
}

/** Start of a civil day in company time, as a UTC instant (contract `Timestamp`). */
export function startOfDayInstant(civilDate: string): string {
  return new Date(`${civilDate}T00:00:00.000${FILTER_UTC_OFFSET}`).toISOString();
}

/**
 * Screen filters → API query. The "to" date is inclusive on screen; the API's `to` is exclusive,
 * so it becomes the start of the NEXT day.
 */
export function toQuery(filters: AuditFilters): AuditQuery {
  const query: AuditQuery = {};
  if (filters.actor.trim()) query.actor_user_id = filters.actor.trim().toLowerCase();
  if (filters.entityType) query.entity_type = filters.entityType;
  if (filters.action) query.action = filters.action;
  if (filters.from) query.from = startOfDayInstant(filters.from);
  if (filters.to) query.to = startOfDayInstant(addDays(filters.to, 1));
  return query;
}

export function isFiltered(filters: AuditFilters, defaults: AuditFilters): boolean {
  return (
    filters.actor.trim() !== '' ||
    filters.entityType !== '' ||
    filters.action !== '' ||
    filters.from !== defaults.from ||
    filters.to !== defaults.to
  );
}

/** One row of the before/after table. */
export interface ChangeRow {
  field: string;
  before: unknown;
  after: unknown;
  hasBefore: boolean;
  hasAfter: boolean;
}

/** `before`/`after` hold only the changed fields; list each field once, in first-seen order. */
// The contract's `before`/`after` are free-form objects (generated as `Record<string, never>`), so they
// are read as unknown values here.
export function changeRows(event: { before: unknown; after: unknown }): ChangeRow[] {
  const before = (event.before ?? {}) as Record<string, unknown>;
  const after = (event.after ?? {}) as Record<string, unknown>;
  const fields = [...new Set([...Object.keys(before), ...Object.keys(after)])];
  return fields.map((field) => ({
    field,
    before: before[field],
    after: after[field],
    hasBefore: field in before,
    hasAfter: field in after,
  }));
}

/** Company-name fields, as the profile event (`display_name_*`) and the settings store (`company.*`) name them. */
const COMPANY_NAME_FIELDS: Record<string, string> = {
  display_name_ar: 'company.field.name_ar',
  display_name_en: 'company.field.name_en',
  'company.display_name_ar': 'company.field.name_ar',
  'company.display_name_en': 'company.field.name_en',
};

/**
 * The `admin` i18n key that labels a changed field, or null when there is none (the screen then shows
 * the code). Field names follow the screens that edit them: legal-entity fields, company names,
 * setting keys.
 */
export function fieldLabelKey(entityType: string, field: string): string | null {
  const companyName = COMPANY_NAME_FIELDS[field];
  if (companyName) return companyName;
  if (entityType === 'legal_entity') return `entities.field.${field}`;
  if (entityType === 'tenant_setting') return `settings.key.${i18nKeyOf(field)}.label`;
  return null;
}

/** i18n keys cannot contain dots: `tenancy.setting.update` → `tenancy_setting_update`. */
export function i18nKeyOf(code: string): string {
  return code.replaceAll('.', '_');
}
