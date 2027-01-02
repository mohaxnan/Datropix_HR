import type {
  Audience,
  FormChange,
  FormField,
  PublishCheck,
  PublishIssue,
  RequestTemplate,
  RequestType,
  StepSpec,
} from '@/modules/approvals/approvalsTypes';
import type { StoredChain } from './approvalsHandlers';

/**
 * The request-designer part of the approvals mock (T-0147 contract): form versions, keys that are never
 * reused, answers checks, facts from answers, publish check, starter templates. Pure helpers; the MSW
 * handlers in `approvalsHandlers.ts` call them. Synthetic data only.
 */

export interface FormVersionRow {
  version: number;
  fields: FormField[];
  published_at: string;
}

export interface TypeForms {
  published: FormVersionRow[];
  draft: FormField[] | null;
  draftUpdatedAt: string | null;
  /** Last field number handed out (`f1`, `f2` …): keys are never reused. */
  lastKey: number;
  /** Last option number per field key. */
  lastOption: Record<string, number>;
}

export function emptyForms(): TypeForms {
  return { published: [], draft: null, draftUpdatedAt: null, lastKey: 0, lastOption: {} };
}

export function latestPublished(forms: TypeForms | undefined): FormVersionRow | null {
  return forms?.published.at(-1) ?? null;
}

class FieldIssue extends Error {
  readonly field: string;
  readonly code: string;
  constructor(field: string, code: string) {
    super(code);
    this.field = field;
    this.code = code;
  }
}
export { FieldIssue };

/** Gives new fields their `fN` key and new options their `oN` code (never reused), and checks the basics. */
export function assignKeys(forms: TypeForms, fields: readonly FormField[]): FormField[] {
  if (fields.length > 30) throw new FieldIssue('fields', 'TOO_MANY');
  return fields.map((field, index) => {
    const label = (text: string | undefined, path: string) => {
      if (!text?.trim()) throw new FieldIssue(`fields[${index}].${path}`, 'REQUIRED');
      if (text.trim().length > 100) throw new FieldIssue(`fields[${index}].${path}`, 'TOO_LONG');
    };
    label(field.label_ar, 'label_ar');
    label(field.label_en, 'label_en');
    let key = field.key ?? null;
    if (!key) {
      forms.lastKey += 1;
      key = `f${forms.lastKey}`;
    }
    const isChoice = field.field_type === 'SINGLE_CHOICE' || field.field_type === 'MULTI_CHOICE';
    let options = field.options;
    if (isChoice) {
      if (!options || options.length < 2) throw new FieldIssue(`fields[${index}].options`, 'TOO_FEW');
      options = options.map((option) => {
        if (option.code) return option;
        forms.lastOption[key!] = (forms.lastOption[key!] ?? 0) + 1;
        return { ...option, code: `o${forms.lastOption[key!]}` };
      });
    }
    return { ...field, key, required: !!field.required, ...(isChoice ? { options } : {}) };
  });
}

function collect(node: unknown, into: Set<string>) {
  if (!node || typeof node !== 'object') return;
  const value = node as Record<string, unknown>;
  if (typeof value.field === 'string') into.add(value.field);
  for (const key of ['all', 'any']) if (Array.isArray(value[key])) for (const child of value[key] as unknown[]) collect(child, into);
}

/** The `request.*` keys a chain condition reads. */
export function conditionKeys(chain: StoredChain): string[] {
  const fields = new Set<string>();
  collect(chain.condition, fields);
  return [...fields].filter((field) => field.startsWith('request.')).map((field) => field.slice('request.'.length));
}

const DATE = /^\d{4}-\d{2}-\d{2}$/;
const has = (value: number | null | undefined): value is number => value !== null && value !== undefined;
const daysFrom = (from: string, to: string) => Math.round((Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / 86_400_000);

function visible(field: FormField, fields: readonly FormField[], answers: Record<string, unknown>): boolean {
  if (!field.show_if) return true;
  const trigger = fields.find((candidate) => candidate.key === field.show_if!.field_key);
  if (!trigger || !visible(trigger, fields, answers)) return false;
  const value = answers[field.show_if.field_key];
  return trigger.field_type === 'YES_NO' ? value === (field.show_if.yes ?? true) : value === field.show_if.option_code;
}

/** The server's answers check: `answers.{key}` REQUIRED / INVALID_VALUE / TOO_LONG / OUT_OF_RANGE. */
export function answerErrors(fields: readonly FormField[], answers: Record<string, unknown>, today: string) {
  const errors: Array<{ field: string; code: string }> = [];
  const add = (key: string, code: string) => errors.push({ field: `answers.${key}`, code });
  for (const field of fields) {
    const key = field.key!;
    const value = answers[key];
    if (!visible(field, fields, answers)) continue;
    if (value === undefined || value === null || value === '' || (Array.isArray(value) && value.length === 0)) {
      if (field.required) add(key, 'REQUIRED');
      continue;
    }
    switch (field.field_type) {
      case 'SHORT_TEXT':
      case 'LONG_TEXT':
        if (typeof value !== 'string') add(key, 'INVALID_VALUE');
        else if (value.length > (field.max_length ?? (field.field_type === 'SHORT_TEXT' ? 100 : 1000))) add(key, 'TOO_LONG');
        break;
      case 'NUMBER':
      case 'AMOUNT':
        if (typeof value !== 'number' || !Number.isInteger(value)) add(key, 'INVALID_VALUE');
        else if ((has(field.min) && value < field.min) || (has(field.max) && value > field.max)) add(key, 'OUT_OF_RANGE');
        break;
      case 'DATE':
        if (typeof value !== 'string' || !DATE.test(value)) add(key, 'INVALID_VALUE');
        else {
          const offset = daysFrom(today, value);
          if ((has(field.min_days_from_today) && offset < field.min_days_from_today) || (has(field.max_days_from_today) && offset > field.max_days_from_today)) {
            add(key, 'OUT_OF_RANGE');
          }
        }
        break;
      case 'DATE_RANGE': {
        const range = value as { from?: string; to?: string };
        if (!range.from || !range.to || !DATE.test(range.from) || !DATE.test(range.to) || range.to < range.from) add(key, 'INVALID_VALUE');
        else if (field.max_days && daysFrom(range.from, range.to) + 1 > field.max_days) add(key, 'OUT_OF_RANGE');
        break;
      }
      case 'SINGLE_CHOICE':
        if (!field.options?.some((option) => option.code === value)) add(key, 'INVALID_VALUE');
        break;
      case 'MULTI_CHOICE':
        if (!Array.isArray(value) || value.some((code) => !field.options?.some((option) => option.code === code))) add(key, 'INVALID_VALUE');
        break;
      case 'ATTACHMENT':
        if (!Array.isArray(value)) add(key, 'INVALID_VALUE');
        else if (value.length > (field.max_files ?? 1)) add(key, 'OUT_OF_RANGE');
        break;
      case 'YES_NO':
        if (typeof value !== 'boolean') add(key, 'INVALID_VALUE');
        break;
      default:
        if (typeof value !== 'string') add(key, 'INVALID_VALUE');
    }
  }
  return errors;
}

/** Condition facts from the answers (scalars only, D8): codes, numbers, booleans, day counts. */
export function factsFromAnswers(fields: readonly FormField[], answers: Record<string, unknown>, today: string) {
  const facts: Record<string, string | number | boolean> = {};
  for (const field of fields) {
    const value = answers[field.key!];
    if (value === undefined || value === null) continue;
    if (field.field_type === 'SINGLE_CHOICE' && typeof value === 'string') facts[field.key!] = value;
    if ((field.field_type === 'NUMBER' || field.field_type === 'AMOUNT') && typeof value === 'number') facts[field.key!] = value;
    if (field.field_type === 'YES_NO' && typeof value === 'boolean') facts[field.key!] = value;
    if (field.field_type === 'DATE' && typeof value === 'string') facts[field.key!] = daysFrom(today, value);
    if (field.field_type === 'DATE_RANGE') {
      const range = value as { from: string; to: string };
      facts[field.key!] = daysFrom(range.from, range.to) + 1;
    }
  }
  return facts;
}

export function isFallback(chain: StoredChain): boolean {
  return chain.active && !chain.condition;
}

/** The publish check of a type: errors, warnings and field changes since the published version. */
export function publishCheck(type: RequestType, forms: TypeForms, chains: readonly StoredChain[], audienceCount: number): PublishCheck {
  const errors: PublishIssue[] = [];
  const warnings: PublishIssue[] = [];
  const published = latestPublished(forms);
  const draft = forms.draft ?? published?.fields ?? [];
  if (type.lifecycle === 'PUBLISHED' && !forms.draft) errors.push({ code: 'NOTHING_TO_PUBLISH', path: '' });
  if (draft.length === 0 && !type.description_ar && !type.module) errors.push({ code: 'NO_FIELDS', path: 'fields' });
  const active = chains.filter((chain) => chain.active);
  if (!active.some(isFallback)) errors.push({ code: 'NO_FALLBACK', path: 'chains' });
  for (const chain of active) {
    for (const key of conditionKeys(chain)) {
      if (!draft.some((field) => field.key === key)) errors.push({ code: 'CONDITION_FIELD_MISSING', path: `chains[${chain.id}].condition` });
    }
  }
  if (audienceCount === 0) errors.push({ code: 'AUDIENCE_EMPTY', path: 'audience' });
  if (active.length > 0 && active.every(isFallback)) warnings.push({ code: 'FALLBACK_ONLY', path: 'chains' });
  const changes: FormChange[] = [];
  for (const field of draft) {
    const before = published?.fields.find((candidate) => candidate.key === field.key);
    if (!before) changes.push({ kind: 'ADDED', field_key: field.key! });
    else if (JSON.stringify(before) !== JSON.stringify(field)) changes.push({ kind: 'CHANGED', field_key: field.key! });
  }
  for (const field of published?.fields ?? []) {
    if (!draft.some((candidate) => candidate.key === field.key)) {
      changes.push({ kind: 'REMOVED', field_key: field.key! });
      warnings.push({ code: 'FIELD_REMOVED', path: `fields.${field.key}` });
    }
  }
  return { next_version: (published?.version ?? 0) + 1, errors, warnings, changes };
}

/** Synthetic company population for the audience count (no employee attributes in the approvals mock). */
export const MOCK_ACTIVE_EMPLOYEES = 128;

export function audienceCount(audience: Audience | null | undefined): number {
  const rules =
    (audience?.legal_entity_ids?.length ?? 0) + (audience?.org_unit_ids?.length ?? 0) + (audience?.role_codes?.length ?? 0) + (audience?.group_ids?.length ?? 0) + (audience?.min_service_months ? 1 : 0);
  const base = rules > 0 ? Math.max(0, 40 - rules * 7) : MOCK_ACTIVE_EMPLOYEES;
  return Math.max(0, base + (audience?.include?.length ?? 0) - (audience?.exclude?.length ?? 0));
}

/** Who may submit (mock): excluded → no; included → yes; rules → yes (no attributes to test in the mock). */
export function eligible(audience: Audience | null | undefined, employeeId: string | null): boolean {
  if (employeeId && audience?.exclude?.includes(employeeId)) return false;
  return true;
}

const choice = (labels: Array<[string, string]>) => labels.map(([label_ar, label_en]) => ({ code: null, label_ar, label_en }));

/** Starter templates (spec 10 §8.4). */
export function templateOf(template: RequestTemplate): {
  category: RequestType['category'];
  fields: FormField[];
  chains: Array<{ name: string; priority: number; condition: Record<string, unknown> | null; steps: StepSpec[] }>;
} {
  const manager: StepSpec = { actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 2, on_timeout: 'ESCALATE' };
  const hr: StepSpec = { actor: 'ROLE', role_code: 'hr_admin', sla_days: 3, on_timeout: 'ESCALATE' };
  switch (template) {
    case 'GENERAL_HR':
      return {
        category: 'PEOPLE',
        fields: [
          {
            key: null,
            field_type: 'SINGLE_CHOICE',
            label_ar: 'الموضوع',
            label_en: 'Subject',
            required: true,
            options: choice([
              ['استفسار', 'Question'],
              ['تعديل بيانات', 'Data change'],
              ['شكوى', 'Complaint'],
              ['أخرى', 'Other'],
            ]),
          },
          { key: null, field_type: 'LONG_TEXT', label_ar: 'التفاصيل', label_en: 'Details', required: true, max_length: 1000 },
        ],
        chains: [{ name: 'مدير الموارد البشرية', priority: 1, condition: null, steps: [hr] }],
      };
    case 'EXPENSE_CLAIM':
      return {
        category: 'FINANCE',
        fields: [
          {
            key: null,
            field_type: 'SINGLE_CHOICE',
            label_ar: 'نوع المصروف',
            label_en: 'Expense type',
            required: true,
            options: choice([
              ['مواصلات', 'Transport'],
              ['ضيافة', 'Hospitality'],
              ['مستلزمات', 'Supplies'],
              ['أخرى', 'Other'],
            ]),
          },
          { key: null, field_type: 'AMOUNT', label_ar: 'المبلغ', label_en: 'Amount', required: true, min: 1 },
          { key: null, field_type: 'DATE', label_ar: 'تاريخ المصروف', label_en: 'Expense date', required: true, max_days_from_today: 0 },
          { key: null, field_type: 'LONG_TEXT', label_ar: 'التفاصيل', label_en: 'Details', required: false, max_length: 1000 },
        ],
        chains: [
          {
            name: 'مبلغ أكبر من 1,000 ر.س',
            priority: 200,
            condition: { all: [{ field: 'request.f2', op: 'gt', value: 100000 }] },
            steps: [manager, { actor: 'ROLE', role_code: 'hr_officer', sla_days: 2, on_timeout: 'ESCALATE' }, hr],
          },
          { name: 'المسار العام', priority: 1, condition: null, steps: [manager, { actor: 'ROLE', role_code: 'hr_officer', sla_days: 2, on_timeout: 'ESCALATE' }] },
        ],
      };
    case 'SHIFT_CHANGE':
      return {
        category: 'TIME',
        fields: [
          { key: null, field_type: 'DATE_RANGE', label_ar: 'الفترة', label_en: 'Period', required: true, max_days: 90 },
          {
            key: null,
            field_type: 'SINGLE_CHOICE',
            label_ar: 'الدوام المطلوب',
            label_en: 'Requested shift',
            required: true,
            display: 'RADIO',
            options: choice([
              ['صباحي', 'Morning'],
              ['مسائي', 'Evening'],
              ['ليلي', 'Night'],
            ]),
          },
          { key: null, field_type: 'LONG_TEXT', label_ar: 'السبب', label_en: 'Reason', required: true, max_length: 1000 },
        ],
        chains: [{ name: 'المدير المباشر', priority: 1, condition: null, steps: [manager] }],
      };
    default:
      return {
        category: 'PEOPLE',
        fields: [
          { key: null, field_type: 'SHORT_TEXT', label_ar: 'اسم البرنامج', label_en: 'Programme name', required: true, max_length: 100 },
          { key: null, field_type: 'DATE_RANGE', label_ar: 'الفترة', label_en: 'Period', required: true, max_days: 180 },
          { key: null, field_type: 'AMOUNT', label_ar: 'التكلفة التقديرية', label_en: 'Estimated cost', required: false },
          { key: null, field_type: 'LONG_TEXT', label_ar: 'مبرر الطلب', label_en: 'Justification', required: true, max_length: 1000 },
        ],
        chains: [{ name: 'المدير ثم الموارد البشرية', priority: 1, condition: null, steps: [manager, hr] }],
      };
  }
}
