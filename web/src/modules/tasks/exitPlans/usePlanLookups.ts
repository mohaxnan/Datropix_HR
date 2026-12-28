import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { groupsApi } from '@/modules/people/groups/groupsApi';
import type { Named } from '../admin/RuleDialog';
import { useRuleLookups } from '../admin/useRuleLookups';
import { useTasksTranslation } from '../useTasksTranslation';
import { AUDIENCE_MAX, type Audience, audienceMode } from './planModel';

/** `undefined` = still loading, `null` = could not be read (refused or failed). */
type Names = Named[] | null | undefined;

/**
 * Every name an exit plan needs: what a rule needs, plus the roles by code, the employee groups and the
 * employees the caller may see. Each list may be refused on its own; the server still checks what is sent.
 */
export function usePlanLookups() {
  const client = useApiClient();
  const pick = usePick();
  const person = usePersonLabel();
  const rule = useRuleLookups();
  const roles = useApiLoad(() => approvalsApi.listRoles(client), [client]);
  const groups = useApiLoad(() => groupsApi.list(client), [client]);
  const employees = useVisibleEmployees();
  const named = <T,>(state: { status: string; data?: unknown }, items: () => readonly T[], id: (item: T) => string, name: (item: T) => string): Names =>
    state.status === 'loading' ? undefined : state.status === 'ready' ? items().map((item) => ({ id: id(item), name: name(item) })) : null;
  const both = (item: { name_ar: string; name_en: string }) => pick(item.name_ar, item.name_en);
  return {
    rule,
    entities: rule.entities === undefined ? undefined : rule.entities === null ? null : rule.entities.map((item) => ({ id: item.id, name: both(item) })),
    units: rule.units === undefined ? undefined : rule.units === null ? null : rule.units.map((item) => ({ id: item.id, name: both(item) })),
    roles: named(roles.state, () => (roles.state.status === 'ready' ? roles.state.data.roles : []), (role) => role.code, both),
    groups: named(groups.state, () => (groups.state.status === 'ready' ? groups.state.data.items : []), (group) => group.id, both),
    /** `name` carries the employee number (pickers, chips); `plain` is the name alone, for a sentence. */
    employees:
      employees.state.status === 'loading'
        ? undefined
        : employees.state.status === 'ready'
          ? employees.state.data.items.map((employee) => ({ id: employee.id, name: person(employee), plain: both({ name_ar: employee.full_name_ar, name_en: employee.full_name_en }) }))
          : null,
    /** More employees exist than the one page the picker holds. */
    employeesTruncated: employees.state.status === 'ready' && employees.state.data.truncated,
  } as const;
}

export type PlanLookups = ReturnType<typeof usePlanLookups>;

/** «Who the plan applies to» in words, one line per part. Never an id. */
export function useAudienceText(lookups: PlanLookups) {
  const { t } = useTasksTranslation();
  const names = (ids: readonly string[], list: ReadonlyArray<Named & { plain?: string }> | null | undefined): string => {
    if (list === undefined) return t('rule.names_loading');
    const known = ids.flatMap((id) => {
      const item = list?.find((one) => one.id === id);
      return item ? [item.plain ?? item.name] : [];
    });
    const hidden = ids.length - known.length;
    if (hidden > 0) known.push(t('plan.who.unnamed', { n: hidden }));
    return known.join(t('rule.separator'));
  };
  return (audience: Audience): string[] => {
    const mode = audienceMode(audience);
    const include = audience.include ?? [];
    const exclude = audience.exclude ?? [];
    const lines: string[] = [];
    if (mode === 'all') lines.push(t('plan.who.all'));
    if (mode === 'named') lines.push(t('plan.who.named', { names: names(include, lookups.employees) }));
    if (mode === 'rules') {
      const part = (key: string, ids: readonly string[] | undefined, list: Names) => {
        if (ids?.length) lines.push(t(`plan.who.${key}`, { names: names(ids, list) }));
      };
      part('entities', audience.legal_entity_ids, lookups.entities);
      part('units', audience.org_unit_ids, lookups.units);
      part('roles', audience.role_codes, lookups.roles);
      part('groups', audience.group_ids, lookups.groups);
      if (typeof audience.min_service_months === 'number') lines.push(t('plan.who.months', { n: audience.min_service_months }));
      if (include.length > 0) lines.push(t('plan.who.added', { names: names(include, lookups.employees) }));
    }
    if (exclude.length > 0) lines.push(t('plan.who.excluded', { names: names(exclude, lookups.employees) }));
    return lines;
  };
}

export { AUDIENCE_MAX };
