import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { type ConditionModel, conditionModel, opTakesValue, toCondition } from '@/modules/approvals/approvalsForms';
import { type FormField, asApiObject } from '@/modules/approvals/approvalsTypes';
import { parseSar, sarInputValue } from '@/modules/payroll/payrollModel';
import { TITLE_MAX, TITLE_MIN } from '../tasksModel';
import type { TaskPriority, TaskRecordType, TaskTemplate } from '../tasksTypes';

export type TaskRule = Schemas['TaskRule'];
export type TaskRuleInput = Schemas['TaskRuleInput'];
export type TaskRuleLine = Schemas['TaskRuleLine'];
export type TaskRuleCondition = Schemas['TaskRuleCondition'];
export type TaskEventDef = Schemas['TaskEventDef'];
export type TaskAssigneeSpec = Schemas['TaskAssigneeSpec'];
export type TaskAssigneeKind = Schemas['TaskAssigneeKind'];
export type TaskRuleRun = Schemas['TaskRuleRun'];
export type TaskRuleStep = Schemas['TaskRuleStep'];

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
export const RESULT_FIELDS_MAX = 10;
export const RESULT_TO_MAX = 10;

export const ASSIGNEE_KINDS: readonly TaskAssigneeKind[] = ['ROLE', 'PERSON', 'SUBJECT_MANAGER', 'SUBJECT', 'REQUESTER', 'LAST_APPROVER'];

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

export interface ReceiverDraft {
  kind: TaskAssigneeKind;
  membershipId: string;
  roleId: string;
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
  /** `key` of the step it opens after; null = with the event. */
  after: number | null;
  condition: ConditionModel;
  /** What closing asks for; empty = what the template asks for. */
  resultFields: FormField[];
  resultTo: ReceiverDraft[];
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

export function newLine(days: number, after: number | null = null): LineDraft {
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
    after,
    condition: { kind: 'simple', join: 'all', rows: [] },
    resultFields: [],
    resultTo: [],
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
  const blank = rule.lines.map((line) => newLine(line.due.days));
  return {
    eventCode: rule.event_code,
    nameAr: rule.name_ar,
    nameEn: rule.name_en,
    typeCodes: [...(condition?.request_type_codes ?? [])],
    entityIds: [...(condition?.legal_entity_ids ?? [])],
    unitIds: [...(condition?.org_unit_ids ?? [])],
    minAmount: typeof condition?.min_amount === 'number' ? sarInputValue(condition.min_amount) : '',
    lines: rule.lines.map((line, index) => ({
      ...blank[index]!,
      stored: line,
      templateId: line.template_id ?? '',
      title: line.title ?? '',
      details: line.details ?? '',
      checklist: (line.checklist ?? []).join('\n'),
      priority: line.priority ?? '',
      kind: line.assignee.kind,
      membershipId: line.assignee.membership_id ?? '',
      roleId: line.assignee.role_id ?? '',
      after: line.after ? (blank[line.after.line]?.key ?? null) : null,
      condition: conditionModel(line.condition),
      resultFields: [...(line.result_fields ?? [])],
      resultTo: (line.result_to ?? []).map((spec) => ({ kind: spec.kind, membershipId: spec.membership_id ?? '', roleId: spec.role_id ?? '' })),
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

type Templates = readonly TaskTemplate[] | null | undefined;

/** What closing the task of a line asks for: its own fields, else the template's. */
export function asksOfLine(line: Pick<TaskRuleLine, 'result_fields' | 'template_id'>, templates: Templates): readonly FormField[] {
  if (line.result_fields?.length) return line.result_fields;
  return (templates ?? []).find((item) => item.id === line.template_id)?.result_fields ?? [];
}

export function asksOf(line: LineDraft, templates: Templates): readonly FormField[] {
  return asksOfLine({ result_fields: line.resultFields, template_id: line.templateId }, templates);
}

/** The server takes the keys and option codes of the client, so that a condition in the same save can name them. */
export function withKeys(fields: readonly FormField[]): FormField[] {
  const next = (prefix: string, taken: ReadonlyArray<string | null | undefined>) => {
    let last = Math.max(0, ...taken.map((key) => (key?.startsWith(prefix) ? Number(key.slice(prefix.length)) || 0 : 0)));
    return () => `${prefix}${(last += 1)}`;
  };
  const key = next('f', fields.map((field) => field.key));
  return fields.map((field) => {
    const code = next('o', (field.options ?? []).map((option) => option.code));
    return { ...field, key: field.key ?? key(), options: field.options?.map((option) => ({ ...option, code: option.code ?? code() })) };
  });
}

/** Which question `result.{key}` means for a line: the same key under another step is another question. */
function questionOf(line: LineDraft, lines: readonly LineDraft[], templates: Templates, path: string): string | null {
  const parent = lines.find((other) => other.key === line.after);
  const field = parent ? asksOf(parent, templates).find((item) => `result.${item.key}` === path) : undefined;
  return parent && field ? [parent.key, parent.resultFields.length > 0 ? 'own' : parent.templateId, field.key, field.field_type].join(' ') : null;
}

const asksAboutResult = (model: ConditionModel) =>
  model.kind === 'complex' ? JSON.stringify(model.raw).includes('"result.') : model.rows.some((row) => row.field.startsWith('result.'));

/**
 * After any change of the steps: a condition whose question is gone, or now means another question, is
 * emptied. The save then asks for it, instead of a step that opens for the wrong reason.
 */
export function reconcile(before: readonly LineDraft[], after: readonly LineDraft[], templates: Templates): LineDraft[] {
  return after.map((line) => {
    const old = before.find((other) => other.key === line.key);
    if (!old || !asksAboutResult(line.condition)) return line;
    const same = (path: string) => questionOf(old, before, templates, path) === questionOf(line, after, templates, path);
    const { condition } = line;
    if (condition.kind === 'complex') {
      const paths = JSON.stringify(condition.raw).match(/result\.[a-z0-9_]+/g) ?? [];
      return paths.every(same) ? line : { ...line, condition: { kind: 'simple', join: 'all', rows: [{ field: '', op: 'eq', value: '' }] } };
    }
    const rows = condition.rows.map((row) => (row.field.startsWith('result.') && !same(row.field) ? { field: '', op: 'eq' as const, value: '' } : row));
    return { ...line, condition: { ...condition, rows } };
  });
}

/** Without the step; what came after it now comes after the step before it. */
export function removeLine(lines: readonly LineDraft[], key: number): LineDraft[] {
  const gone = lines.find((line) => line.key === key);
  return lines.filter((line) => line.key !== key).map((line) => (line.after === key ? { ...line, after: gone?.after ?? null } : line));
}

/** A step stays below the step it opens after. */
export function canMove(lines: readonly LineDraft[], index: number, delta: -1 | 1): boolean {
  const upper = lines[Math.min(index, index + delta)];
  const lower = lines[Math.max(index, index + delta)];
  return !!upper && !!lower && lower.after !== upper.key;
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

function dueKindOf(line: LineDraft) {
  return line.stored?.due.kind ?? 'AFTER_EVENT';
}

const specOf = (who: ReceiverDraft): TaskAssigneeSpec => ({
  kind: who.kind,
  membership_id: who.kind === 'PERSON' ? who.membershipId : null,
  role_id: who.kind === 'ROLE' ? who.roleId : null,
});

/** The steps as the server takes them. Also read while the form is not complete, for the summary of a step. */
export function apiLines(lines: readonly LineDraft[]): TaskRuleLine[] {
  return lines.map((line) => {
    const above = lines.findIndex((other) => other.key === line.after);
    const { condition } = toCondition(line.condition, { withResult: true });
    const started = line.condition.kind === 'simple' && line.condition.rows.length > 0;
    return {
      ...line.stored,
      template_id: line.templateId || null,
      title: line.title.trim() || null,
      details: line.details.trim() || null,
      checklist: checklistItems(line.checklist),
      priority: line.priority || null,
      assignee: specOf(line),
      due: { kind: dueKindOf(line), days: wholeNumber(line.days) ?? 0 },
      after: above < 0 ? null : { line: above },
      // An unfinished condition reads as one: the summary says so.
      condition: condition || started ? asApiObject(condition ?? { all: [{ field: '', op: 'eq', value: '' }] }) : null,
      result_fields: line.resultFields,
      result_to: line.resultTo.map(specOf),
    };
  });
}

/** What a condition may ask the request: path → how it is compared. */
export type AskedTypes = ReadonlyMap<string, FormField['field_type']>;
const COUNTED: ReadonlySet<FormField['field_type']> = new Set(['NUMBER', 'AMOUNT', 'DATE', 'DATE_RANGE']);

function conditionErrors(line: LineDraft, at: string, asks: readonly FormField[], request: AskedTypes | null, sameScope: boolean): RuleErrors {
  const errors: RuleErrors = {};
  if (line.condition.kind === 'complex') return errors;
  const { rows, join } = line.condition;
  const checked = toCondition(line.condition, { withResult: true });
  rows.forEach((row, n) => {
    const path = `${at}.condition.${join}[${n}]`;
    const answer = row.field.startsWith('result.') ? asks.find((field) => `result.${field.key}` === row.field) : undefined;
    if (!row.field) errors[`${path}.field`] = 'REQUIRED';
    else if (row.field.startsWith('result.') && !answer) errors[`${path}.field`] = 'UNKNOWN_FIELD';
    // The server does not refuse a name the request does not carry: the step would just never open.
    else if (!answer && request && !request.has(row.field) && !(sameScope && JSON.stringify(line.stored?.condition ?? null).includes(`"${row.field}"`))) {
      errors[`${path}.field`] = 'NOT_IN_REQUEST';
    }
    if (errors[`${path}.field`]) return;
    const type = answer?.field_type ?? request?.get(row.field);
    if (checked.errors[n]?.value) errors[`${path}.value`] = row.value.trim() ? 'INVALID_VALUE' : 'REQUIRED';
    else if (opTakesValue(row.op) && type && COUNTED.has(type) && !/^-?\d{1,15}$/.test(toLatinDigits(row.value.trim()))) errors[`${path}.value`] = 'NOT_A_NUMBER';
  });
  return errors;
}

export function validateRule(
  draft: RuleDraft,
  version: number | null,
  known: {
    templates?: Templates;
    /** Null = not all of it could be read, so nothing is refused for it. */
    request?: AskedTypes | null;
    /** The rule still covers the requests it was saved for. */
    sameScope?: boolean;
  } = {},
): { errors: RuleErrors; input: TaskRuleInput | null } {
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

  draft.lines.forEach((line, index) => {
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
    const days = wholeNumber(line.days);
    if (days === null || days > DUE_MAX || days < (dueKindOf(line) === 'EVENT_DATE' ? -DUE_MAX : 0)) errors[`${at}.due.days`] = 'OUT_OF_RANGE';
    line.resultTo.forEach((who, n) => {
      if (who.kind === 'PERSON' && !who.membershipId) errors[`${at}.result_to[${n}].membership_id`] = 'REQUIRED';
      if (who.kind === 'ROLE' && !who.roleId) errors[`${at}.result_to[${n}].role_id`] = 'REQUIRED';
    });
    const parent = draft.lines.find((other) => other.key === line.after);
    Object.assign(errors, conditionErrors(line, at, parent ? asksOf(parent, known.templates) : [], known.request ?? null, known.sameScope ?? false));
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
      lines: apiLines(draft.lines),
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
