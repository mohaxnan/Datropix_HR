import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { tasksApi } from '../tasksApi';
import type { TaskTemplate } from '../tasksTypes';
import { useTaskDirectory } from '../useTaskDirectory';
import { useTasksTranslation } from '../useTasksTranslation';
import type { TaskAssigneeSpec, TaskRule, TaskRuleLine } from './ruleModel';

/** `undefined` = still loading, `null` = could not load. */
function listOf<R, T>(state: LoadState<R>, items: (data: R) => readonly T[] | undefined): readonly T[] | null | undefined {
  if (state.status === 'loading') return undefined;
  return state.status === 'ready' ? (items(state.data) ?? null) : null;
}

/** Every name a rule needs: the server gives ids and codes only. Each list may be refused on its own. */
export function useRuleLookups() {
  const client = useApiClient();
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const entities = useApiLoad(() => approvalsApi.listLegalEntities(client), [client]);
  const units = useApiLoad(() => approvalsApi.listOrgUnits(client), [client]);
  const templates = useApiLoad(() => tasksApi.templates(client), [client]);
  const directory = useTaskDirectory();
  return {
    types: listOf(types.state, (data) => data.items),
    entities: listOf(entities.state, (data) => data.items),
    units: listOf(units.state, (data) => data.items),
    templates: listOf(templates.state, (data) => data.items),
    directory,
  };
}

export type RuleLookups = ReturnType<typeof useRuleLookups>;

/** «{employee}» as words: the list shows what the assignee will read. */
export function useTitleText() {
  const { t } = useTasksTranslation();
  return (pattern: string): string =>
    pattern
      .replaceAll('{employee}', t('rule.placeholder.employee'))
      .replace(/\{(record_number|date)\}/g, '')
      .replace(/\s{2,}/g, ' ')
      .trim();
}

/** The words of a rule: its condition, and each step's title and person. Never an id. */
export function useRuleText(lookups: RuleLookups) {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const person = usePersonLabel();
  const titleText = useTitleText();

  function names<T>(ids: readonly string[], list: readonly T[] | null | undefined, id: (item: T) => string, name: (item: T) => string): string {
    const known = (list ?? []).filter((item) => ids.includes(id(item))).map(name);
    const missing = ids.length - known.length;
    if (list === undefined) return t('rule.names_loading');
    if (missing > 0) known.push(t('rule.names_missing', { count: missing }));
    return known.join(t('rule.separator'));
  }

  function conditions(rule: TaskRule): string[] {
    const condition = rule.condition;
    if (!condition) return [];
    const lines: string[] = [];
    const types = condition.request_type_codes ?? [];
    const entities = condition.legal_entity_ids ?? [];
    const units = condition.org_unit_ids ?? [];
    if (types.length > 0) {
      lines.push(t('rule.if.types', { names: names(types, lookups.types, (type) => type.code, (type) => pick(type.name_ar, type.name_en)) }));
    }
    if (entities.length > 0) {
      lines.push(t('rule.if.entities', { names: names(entities, lookups.entities, (item) => item.id, (item) => pick(item.name_ar, item.name_en)) }));
    }
    if (units.length > 0) {
      lines.push(t('rule.if.units', { names: names(units, lookups.units, (item) => item.id, (item) => pick(item.name_ar, item.name_en)) }));
    }
    if (typeof condition.min_amount === 'number') lines.push(t('rule.if.amount', { amount: formatSar(condition.min_amount) }));
    return lines;
  }

  function roleName(id: string | null | undefined): string {
    const role = (lookups.directory.roles ?? []).find((item) => item.id === id);
    return role ? t('people.pool', { role: lookups.directory.roleName(role) }) : t('rule.who.role_unnamed');
  }

  const assignee = (line: TaskRuleLine): string => whoText(line.assignee);

  function whoText({ kind, membership_id, role_id }: TaskAssigneeSpec): string {
    if (kind === 'ROLE') return roleName(role_id);
    if (kind === 'PERSON') {
      const employee = (lookups.directory.members ?? []).find((item) => item.membership_id === membership_id)?.employee;
      return employee ? person(employee) : t('rule.who.person_unnamed');
    }
    return t(`rule.who.${kind}`);
  }

  const templateOf = (line: TaskRuleLine): TaskTemplate | undefined => (lookups.templates ?? []).find((item) => item.id === line.template_id);

  function title(line: TaskRuleLine): string {
    const text = line.title ?? templateOf(line)?.title_pattern;
    return text ? titleText(text) : t('rule.step_template');
  }

  return { conditions, assignee, person: whoText, title, titleText, roleName };
}
