import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { parseSar, sarInputValue } from '@/modules/payroll/payrollModel';
import { TITLE_MAX, TITLE_MIN } from '../tasksModel';
import type { TaskPriority, TaskRecordType, TaskTemplate } from '../tasksTypes';

export type TaskRule = Schemas['TaskRule'];
export type TaskRuleInput = Schemas['TaskRuleInput'];
export type TaskRuleLine = Schemas['TaskRuleLine'];
export type TaskRuleCondition = Schemas['TaskRuleCondition'];
export type TaskEventDef = Schemas['TaskEventDef'];
export type TaskAssigneeKind = Schemas['TaskAssigneeKind'];

export const RULES_PATH = '/tasks/rules';
export const REQUEST_APPROVED = 'REQUEST_APPROVED';
/** The server's limits (backend `tasks::rules`). */
export const LINES_MAX = 20;
export const NAME_MAX = 200;
export const DETAILS_MAX = 4000;
export const CHECKLIST_MAX = 50;
export const CONDITION_MAX = 50;
export const DUE_MAX = 365;
export const ESCALATION_MAX = 60;

export const ASSIGNEE_KINDS: readonly TaskAssigneeKind[] = ['ROLE', 'PERSON', 'SUBJECT_MANAGER', 'SUBJECT', 'LAST_APPROVER'];

/** The event a module's own request raises beside REQUEST_APPROVED, and the record its tasks link to. */
const MODULE_EVENTS: Readonly<Record<string, { event: string; record: TaskRecordType }>> = {
  leave: { event: 'LEAVE_APPROVED', record: 'LEAVE_REQUEST' },
  loans: { event: 'LOAN_APPROVED', record: 'LOAN' },
  letters: { event: 'LETTER_APPROVED', record: 'LETTER' },
};

export function moduleRecordType(module: string | null | undefined): TaskRecordType | null {
  return module ? (MODULE_EVENTS[module]?.record ?? null) : null;
}

/** The rules the server would apply when a request of `type` is approved (engine `matches`, types only). */
export function rulesForType(rules: readonly TaskRule[], type: { code: string; module: string | null }): TaskRule[] {
  const own = type.module ? MODULE_EVENTS[type.module]?.event : undefined;
  return rules.filter((rule) => {
    if (rule.event_code !== REQUEST_APPROVED && rule.event_code !== own) return false;
    const codes = rule.condition?.request_type_codes ?? [];
    return codes.length === 0 || codes.includes(type.code);
  });
}

/** True when the server raises the rule's event today. */
export function isAvailable(rule: Pick<TaskRule, 'event_code'>, events: readonly TaskEventDef[]): boolean {
  return events.some((event) => event.code === rule.event_code && event.available);
}

/** A step the server skips today: it is limited to a leaving reason or a contract type. */
export function isSkippedLine(line: TaskRuleLine): boolean {
  return (line.termination_reasons ?? []).length > 0 || (line.contract_types ?? []).length > 0;
}

export interface LineDraft {
  /** Stable React key. */
  key: number;
  /** The stored line: what this form does not show (plan conditions, the due kind) is sent back as it was. */
  stored: TaskRuleLine | null;
  templateId: string;
  title: string;
  details: string;
  /** One item per line of text. */
  checklist: string;
  /** Empty = the template's priority, or normal. */
  priority: TaskPriority | '';
  kind: TaskAssigneeKind;
  membershipId: string;
  roleId: string;
  days: string;
}

export interface RuleDraft {
  eventCode: string;
  nameAr: string;
  nameEn: string;
  typeCodes: string[];
  entityIds: string[];
  unitIds: string[];
  minAmount: string;
  lines: LineDraft[];
  escalationRoleId: string;
  escalationDays: string;
  reassignAllowed: boolean;
  enabled: boolean;
}

let lineKey = 0;

export function newLine(days: number): LineDraft {
  lineKey += 1;
  return {
    key: lineKey,
    stored: null,
    templateId: '',
    title: '',
    details: '',
    checklist: '',
    priority: '',
    kind: 'ROLE',
    membershipId: '',
    roleId: '',
    days: String(days),
  };
}

export function defaultDays(events: readonly TaskEventDef[], code: string): number {
  return events.find((event) => event.code === code)?.default_due_days ?? 0;
}

export function newRule(eventCode: string, days: number, preset: Partial<RuleDraft> = {}): RuleDraft {
  return {
    eventCode,
    nameAr: '',
    nameEn: '',
    typeCodes: [],
    entityIds: [],
    unitIds: [],
    minAmount: '',
    lines: [newLine(days)],
    escalationRoleId: '',
    escalationDays: '',
    reassignAllowed: true,
    enabled: true,
    ...preset,
  };
}

export function draftOf(rule: TaskRule): RuleDraft {
  const condition = rule.condition;
  return {
    eventCode: rule.event_code,
    nameAr: rule.name_ar,
    nameEn: rule.name_en,
    typeCodes: [...(condition?.request_type_codes ?? [])],
    entityIds: [...(condition?.legal_entity_ids ?? [])],
    unitIds: [...(condition?.org_unit_ids ?? [])],
    minAmount: typeof condition?.min_amount === 'number' ? sarInputValue(condition.min_amount) : '',
    lines: rule.lines.map((line) => ({
      ...newLine(line.due.days),
      stored: line,
      templateId: line.template_id ?? '',
      title: line.title ?? '',
      details: line.details ?? '',
      checklist: (line.checklist ?? []).join('\n'),
      priority: line.priority ?? '',
      kind: line.assignee.kind,
      membershipId: line.assignee.membership_id ?? '',
      roleId: line.assignee.role_id ?? '',
    })),
    escalationRoleId: rule.escalation_role_id ?? '',
    escalationDays: rule.escalation_days ? String(rule.escalation_days) : '',
    reassignAllowed: rule.reassign_allowed,
    enabled: rule.enabled,
  };
}

/** Picking a template fills whom and when: the server takes only the text and the priority from it. */
export function withTemplate(line: LineDraft, template: TaskTemplate | null): LineDraft {
  if (!template) return { ...line, templateId: '' };
  const next = { ...line, templateId: template.id };
  if (typeof template.due_offset_days === 'number') next.days = String(template.due_offset_days);
  if (template.assignee) {
    next.kind = template.assignee.kind;
    next.membershipId = template.assignee.membership_id ?? '';
    next.roleId = template.assignee.role_id ?? '';
  }
  return next;
}

export function checklistItems(text: string): string[] {
  return text
    .split('\n')
    .map((item) => item.trim())
    .filter(Boolean);
}

/** Field path as the server names it (`lines[0].title`) → an error code of `rule.err`. */
export type RuleErrors = Record<string, string>;

function wholeNumber(text: string): number | null {
  const digits = toLatinDigits(text.trim());
  return /^-?\d{1,4}$/.test(digits) ? Number(digits) : null;
}

/** The stored rule's own body, to switch it on or off without touching anything else. */
export function inputOf(rule: TaskRule, enabled: boolean): TaskRuleInput {
  return {
    event_code: rule.event_code,
    name_ar: rule.name_ar,
    name_en: rule.name_en,
    condition: rule.condition,
    lines: rule.lines,
    escalation_role_id: rule.escalation_role_id,
    escalation_days: rule.escalation_days,
    reassign_allowed: rule.reassign_allowed,
    enabled,
    version: rule.version,
  };
}

export function validateRule(draft: RuleDraft, version: number | null): { errors: RuleErrors; input: TaskRuleInput | null } {
  const errors: RuleErrors = {};
  const nameAr = draft.nameAr.trim();
  const nameEn = draft.nameEn.trim();
  for (const [field, name] of [
    ['name_ar', nameAr],
    ['name_en', nameEn],
  ] as const) {
    if (!name) errors[field] = 'REQUIRED';
    else if ([...name].length > NAME_MAX) errors[field] = 'TOO_LONG';
  }
  if (!draft.eventCode) errors.event_code = 'REQUIRED';
  if (draft.lines.length === 0) errors.lines = 'REQUIRED';

  const minAmount = draft.minAmount.trim() ? parseSar(draft.minAmount) : null;
  if (draft.minAmount.trim() && minAmount === null) errors['condition.min_amount'] = 'OUT_OF_RANGE';

  const escalationDays = draft.escalationDays.trim() ? wholeNumber(draft.escalationDays) : null;
  if (draft.escalationDays.trim() && (escalationDays === null || escalationDays < 1 || escalationDays > ESCALATION_MAX)) {
    errors.escalation_days = 'OUT_OF_RANGE';
  }

  const lines = draft.lines.map((line, index): TaskRuleLine => {
    const at = `lines[${index}]`;
    const title = line.title.trim();
    const size = [...title].length;
    if (!title && !line.templateId) errors[`${at}.title`] = 'REQUIRED';
    else if (title && size < TITLE_MIN) errors[`${at}.title`] = 'TOO_SHORT';
    else if (size > TITLE_MAX) errors[`${at}.title`] = 'TOO_LONG';
    const details = line.details.trim();
    if ([...details].length > DETAILS_MAX) errors[`${at}.details`] = 'TOO_LONG';
    const checklist = checklistItems(line.checklist);
    if (checklist.length > CHECKLIST_MAX) errors[`${at}.checklist`] = 'TOO_MANY';
    if (line.kind === 'PERSON' && !line.membershipId) errors[`${at}.assignee.membership_id`] = 'REQUIRED';
    if (line.kind === 'ROLE' && !line.roleId) errors[`${at}.assignee.role_id`] = 'REQUIRED';
    const dueKind = line.stored?.due.kind ?? 'AFTER_EVENT';
    const days = wholeNumber(line.days);
    if (days === null || days > DUE_MAX || days < (dueKind === 'EVENT_DATE' ? -DUE_MAX : 0)) errors[`${at}.due.days`] = 'OUT_OF_RANGE';
    return {
      ...line.stored,
      template_id: line.templateId || null,
      title: title || null,
      details: details || null,
      checklist,
      priority: line.priority || null,
      assignee: {
        kind: line.kind,
        membership_id: line.kind === 'PERSON' ? line.membershipId : null,
        role_id: line.kind === 'ROLE' ? line.roleId : null,
      },
      due: { kind: dueKind, days: days ?? 0 },
    };
  });
  if (Object.keys(errors).length > 0) return { errors, input: null };

  const anyCondition = draft.typeCodes.length > 0 || draft.entityIds.length > 0 || draft.unitIds.length > 0 || minAmount !== null;
  return {
    errors,
    input: {
      event_code: draft.eventCode,
      name_ar: nameAr,
      name_en: nameEn,
      condition: anyCondition
        ? {
            legal_entity_ids: draft.entityIds,
            org_unit_ids: draft.unitIds,
            request_type_codes: draft.typeCodes,
            min_amount: minAmount,
          }
        : null,
      lines,
      escalation_role_id: draft.escalationRoleId || null,
      escalation_days: escalationDays,
      reassign_allowed: draft.reassignAllowed,
      enabled: draft.enabled,
      version,
    },
  };
}

/** The server's field problems under the same paths the form uses. */
export function serverRuleErrors(failure: Pick<ApiFailure, 'details'>): RuleErrors {
  return Object.fromEntries(failure.details.map(({ field, code }) => [field, code]));
}
