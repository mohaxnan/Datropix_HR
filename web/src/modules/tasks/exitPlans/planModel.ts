import type { ApiClient, Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import type { RequestSources } from '../admin/conditionSources';
import type { TaskTemplate } from '../tasksTypes';
import { type LineDraft, type RuleDraft, type RuleErrors, type TaskAssigneeKind, draftOf, newRule, validateRule } from '../admin/ruleModel';

export { isStale } from '../admin/ruleModel';

export type ExitPlan = Schemas['ExitPlan'];
export type ExitPlanInput = Schemas['ExitPlanInput'];
export type ExitPlanStatus = Schemas['ExitPlanStatus'];
export type ExitPlanMatch = Schemas['ExitPlanMatch'];
export type ExitPlanMatchedBy = Schemas['ExitPlanMatchedBy'];
export type Audience = Schemas['Audience'];

export const EXIT_PLANS_PATH = '/tasks/exit-plans';
/** `?employee=<id>` opens the page with the match preview asked for that employee (link from an exit case). */
export const exitPlansHref = (employeeId?: string | null) => (employeeId ? `${EXIT_PLANS_PATH}?employee=${encodeURIComponent(employeeId)}` : EXIT_PLANS_PATH);

/** The catalog event an exit plan runs on (backend `tasks::exit_plans::EXIT_EVENT`); the rules page leaves it to the plans. */
export const EXIT_EVENT = 'EOS_CASE_OPENED';
/** The event's default due days in the server's catalog (`tasks::rules` CATALOG). */
export const EXIT_DEFAULT_DUE_DAYS = 3;
/** An exit has no requester and no approver: the server refuses those two (400 `assignee.kind` NOT_ALLOWED). */
export const PLAN_ASSIGNEE_KINDS: readonly TaskAssigneeKind[] = ['ROLE', 'PERSON', 'SUBJECT_MANAGER', 'SUBJECT'];
/** A plan line is not decided on a request. */
export const NO_REQUEST: RequestSources = { sources: [], loading: false, failed: false };

/** The server's limits of an audience (contract `Audience`). */
export const AUDIENCE_MAX = { entities: 50, units: 50, roles: 20, groups: 20, people: 200 } as const;
const MONTHS_MAX = 600;

/** Every exit-plan call (the generated client only). All need `tasks.rule.manage`. */
export const exitPlansApi = {
  list: (client: ApiClient) => client.GET('/v1/exit-plans'),
  create: (client: ApiClient, body: ExitPlanInput) => client.POST('/v1/exit-plans', { body }),
  update: (client: ApiClient, id: string, body: ExitPlanInput) => client.PUT('/v1/exit-plans/{plan_id}', { params: { path: { plan_id: id } }, body }),
  setStatus: (client: ApiClient, id: string, status: ExitPlanStatus, version: number) =>
    client.POST('/v1/exit-plans/{plan_id}/status', { params: { path: { plan_id: id } }, body: { status, version } }),
  setDefault: (client: ApiClient, id: string, isDefault: boolean, version: number) =>
    client.POST('/v1/exit-plans/{plan_id}/default', { params: { path: { plan_id: id } }, body: { is_default: isDefault, version } }),
  duplicate: (client: ApiClient, id: string) => client.POST('/v1/exit-plans/{plan_id}/duplicate', { params: { path: { plan_id: id } } }),
  match: (client: ApiClient, employeeId: string) => client.GET('/v1/exit-plan-match', { params: { query: { employee_id: employeeId } } }),
  /** The exit cases of one employee, newest first; needs `eos.exit.read`. */
  casesOf: (client: ApiClient, employeeId: string) => client.GET('/v1/eos/exit-cases', { params: { query: { employee_id: employeeId, limit: 50 } } }),
};

// --- who the plan applies to ---------------------------------------------------------------------

/**
 * `all` = everyone; `named` = only the people named (the server reads a plan with names and no rule as
 * theirs alone, `tasks::exit_plans::fit`); `rules` = whoever meets every rule, plus people added by name.
 */
export type AudienceMode = 'all' | 'named' | 'rules';

export interface AudienceDraft {
  mode: AudienceMode;
  entityIds: string[];
  unitIds: string[];
  roleCodes: string[];
  groupIds: string[];
  months: string;
  include: string[];
  exclude: string[];
}

export function hasRules(audience: Audience | null | undefined): boolean {
  return (
    (audience?.legal_entity_ids ?? []).length > 0 ||
    (audience?.org_unit_ids ?? []).length > 0 ||
    (audience?.role_codes ?? []).length > 0 ||
    (audience?.group_ids ?? []).length > 0 ||
    typeof audience?.min_service_months === 'number'
  );
}

export function audienceMode(audience: Audience | null | undefined): AudienceMode {
  if (hasRules(audience)) return 'rules';
  return (audience?.include ?? []).length > 0 ? 'named' : 'all';
}

export function audienceDraftOf(audience: Audience | null | undefined): AudienceDraft {
  return {
    mode: audienceMode(audience),
    entityIds: [...(audience?.legal_entity_ids ?? [])],
    unitIds: [...(audience?.org_unit_ids ?? [])],
    roleCodes: [...(audience?.role_codes ?? [])],
    groupIds: [...(audience?.group_ids ?? [])],
    months: typeof audience?.min_service_months === 'number' ? String(audience.min_service_months) : '',
    include: [...(audience?.include ?? [])],
    exclude: [...(audience?.exclude ?? [])],
  };
}

/** The audience as the server takes it, or the problems under the server's own field names (`audience.<field>`). */
export function toAudience(draft: AudienceDraft): { audience: Audience | null; errors: RuleErrors } {
  const errors: RuleErrors = {};
  const rules = draft.mode === 'rules';
  const text = toLatinDigits(draft.months.trim());
  let months: number | null = null;
  if (rules && text) {
    if (/^\d{1,3}$/.test(text) && Number(text) >= 1 && Number(text) <= MONTHS_MAX) months = Number(text);
    else errors['audience.min_service_months'] = 'OUT_OF_RANGE';
  }
  const include = draft.mode === 'all' ? [] : draft.include;
  if (draft.mode === 'named' && include.length === 0) errors['audience.include'] = 'REQUIRED';
  const audience: Audience = {
    legal_entity_ids: rules ? draft.entityIds : [],
    org_unit_ids: rules ? draft.unitIds : [],
    min_service_months: months,
    role_codes: rules ? draft.roleCodes : [],
    // Not sent when empty (contract).
    ...(rules && draft.groupIds.length > 0 ? { group_ids: draft.groupIds } : {}),
    include,
    exclude: draft.exclude,
  };
  // «By conditions» with nothing chosen would silently mean everyone.
  if (rules && !errors['audience.min_service_months'] && !hasRules(audience) && include.length === 0) errors.audience = 'REQUIRED';
  return { audience: Object.keys(errors).length > 0 ? null : audience, errors };
}

// --- the plan ------------------------------------------------------------------------------------

export interface PlanDraft {
  nameAr: string;
  nameEn: string;
  lines: LineDraft[];
  escalationRoleId: string;
  escalationDays: string;
  reassignAllowed: boolean;
  audience: AudienceDraft;
}

const fromRule = (rule: RuleDraft, audience: AudienceDraft): PlanDraft => ({
  nameAr: rule.nameAr,
  nameEn: rule.nameEn,
  lines: rule.lines,
  escalationRoleId: rule.escalationRoleId,
  escalationDays: rule.escalationDays,
  reassignAllowed: rule.reassignAllowed,
  audience,
});

export function newPlan(): PlanDraft {
  return fromRule(newRule(EXIT_EVENT, EXIT_DEFAULT_DUE_DAYS), audienceDraftOf(null));
}

export function planDraftOf(plan: ExitPlan): PlanDraft {
  // A plan is a task rule plus its audience: the rule's own draft reads the lines.
  const rule = draftOf({ ...plan, event_code: EXIT_EVENT, condition: null, enabled: plan.status === 'PUBLISHED', proof_mode: 'SELF', proof_state: null, seeded: false });
  return fromRule(rule, audienceDraftOf(plan.audience));
}

/** The form checked as the rules check a rule, plus the audience. `version` null = a new plan. */
export function validatePlan(
  draft: PlanDraft,
  version: number | null,
  templates?: readonly TaskTemplate[] | null,
): { errors: RuleErrors; input: ExitPlanInput | null } {
  const rule: RuleDraft = { ...newRule(EXIT_EVENT, EXIT_DEFAULT_DUE_DAYS), ...draft, typeCodes: [], entityIds: [], unitIds: [], minAmount: '', enabled: false };
  const checked = validateRule(rule, version, { templates });
  const who = toAudience(draft.audience);
  const errors = { ...checked.errors, ...who.errors };
  if (!checked.input || !who.audience) return { errors, input: null };
  const { name_ar, name_en, lines, escalation_role_id, escalation_days, reassign_allowed } = checked.input;
  return { errors, input: { name_ar, name_en, audience: who.audience, lines, escalation_role_id, escalation_days, reassign_allowed, version } };
}

/** What may be done with a plan in its state (the server's `transition` and `set_default`). */
export function planActions(plan: Pick<ExitPlan, 'status' | 'is_default'>) {
  const published = plan.status === 'PUBLISHED';
  const archived = plan.status === 'ARCHIVED';
  return {
    edit: !archived,
    publish: plan.status === 'DRAFT',
    unpublish: published,
    makeDefault: published && !plan.is_default,
    dropDefault: published && plan.is_default,
    archive: !archived,
    restore: archived,
    duplicate: true,
  };
}

/** The 409 of an action the plan's state refuses, as a key of `plan.refused`; null = not one of them. */
export function refusalOf(failure: Pick<ApiFailure, 'details'>): 'NO_CHANGE' | 'ARCHIVED' | 'NOT_PUBLISHED' | null {
  for (const { field, code } of failure.details) {
    if ((field === 'status' || field === 'is_default') && (code === 'NO_CHANGE' || code === 'ARCHIVED' || code === 'NOT_PUBLISHED')) return code;
  }
  return null;
}

/** What the page says first about the company's plans as a whole. */
export function coverage(plans: readonly Pick<ExitPlan, 'status' | 'is_default'>[]): 'none_published' | 'no_default' | 'covered' {
  const published = plans.filter((plan) => plan.status === 'PUBLISHED');
  if (published.length === 0) return 'none_published';
  return published.some((plan) => plan.is_default) ? 'covered' : 'no_default';
}
