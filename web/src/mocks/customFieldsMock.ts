import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  CustomField,
  CustomFieldCondition,
  CustomFieldInput,
  CustomFieldUpdate,
  CustomFieldValue,
  CustomFieldValuesInput,
  EmployeeCustomFields,
} from '@/modules/people/fields/fieldsModel';
import { errorBody } from './employeeFileHandlers';

/**
 * The company's own employee fields (T-0238), as `people::custom_fields` answers: same paths, shapes
 * and refusals. `personalRead` / `personalWrite` play the caller's personal-data rights.
 */
export interface CustomFieldsDb {
  fields: CustomField[];
  /** Employee id → field id → value and its version. */
  values: Map<string, Map<string, { value: CustomFieldValue; version: number }>>;
  personalRead: boolean;
  personalWrite: boolean;
}

const pad = (n: number) => String(n).padStart(12, '0');
export const fieldId = (n: number) => `0cf00000-0000-4000-8000-${pad(n)}`;

/** Three fields: a choice of job data with one holder, a personal yes/no, a required number nobody filled in. */
export function createCustomFieldsDb(employeeIds: readonly string[] = []): CustomFieldsDb {
  const fields: CustomField[] = [
    {
      id: fieldId(1),
      field_type: 'SINGLE_CHOICE',
      category: 'JOB',
      label_ar: 'مقاس الزي',
      label_en: 'Uniform size',
      required: false,
      position: 1,
      options: [
        { id: 'opt-s', label_ar: 'صغير', label_en: 'Small' },
        { id: 'opt-m', label_ar: 'وسط', label_en: 'Medium' },
        { id: 'opt-l', label_ar: 'كبير', label_en: 'Large' },
      ],
      archived: false,
      value_count: 0,
      version: 1,
    },
    {
      id: fieldId(2),
      field_type: 'YES_NO',
      category: 'PERSONAL',
      label_ar: 'يحتاج سكنًا',
      label_en: 'Needs housing',
      required: false,
      position: 2,
      options: [],
      archived: false,
      value_count: 0,
      version: 1,
    },
    {
      id: fieldId(3),
      field_type: 'NUMBER',
      category: 'JOB',
      label_ar: 'سنوات الخبرة',
      label_en: 'Years of experience',
      required: true,
      position: 3,
      options: [],
      archived: false,
      value_count: 0,
      version: 1,
    },
  ];
  const db: CustomFieldsDb = { fields, values: new Map(), personalRead: true, personalWrite: true };
  if (employeeIds[0]) setValue(db, employeeIds[0], fieldId(1), { option_ids: ['opt-m'] });
  if (employeeIds[1]) setValue(db, employeeIds[1], fieldId(1), { option_ids: ['opt-l'] });
  if (employeeIds[0]) setValue(db, employeeIds[0], fieldId(2), { yes: true });
  return db;
}

export function setValue(db: CustomFieldsDb, employeeId: string, id: string, value: CustomFieldValue | null): void {
  const own = db.values.get(employeeId) ?? new Map();
  const before = own.get(id);
  if (value === null) own.delete(id);
  else own.set(id, { value, version: (before?.version ?? 0) + 1 });
  db.values.set(employeeId, own);
}

const holders = (db: CustomFieldsDb, id: string) => [...db.values.values()].filter((own) => own.has(id)).length;
const forbidden = () => errorBody(403, 'FORBIDDEN');
const invalid = (field: string, code: string, status = 400) => errorBody(status, status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', [{ field, code }]);
const mayReadField = (db: CustomFieldsDb, field: CustomField) => field.category === 'JOB' || db.personalRead;
const mayWriteField = (db: CustomFieldsDb, field: Pick<CustomField, 'category'>) => field.category === 'JOB' || db.personalWrite;

function shown(db: CustomFieldsDb, field: CustomField): CustomField {
  return { ...field, value_count: mayReadField(db, field) ? holders(db, field.id) : null };
}

function ordered(db: CustomFieldsDb): CustomField[] {
  return [...db.fields].sort((a, b) => Number(a.archived) - Number(b.archived) || a.position - b.position || a.label_ar.localeCompare(b.label_ar));
}

let sequence = 100;
let optionSequence = 0;

/** Labels unique in the company; choices get ids, a left-out held choice is refused. */
function checked(db: CustomFieldsDb, input: CustomFieldInput | CustomFieldUpdate, base: CustomField | null): CustomField | Response {
  const duplicate = (['label_ar', 'label_en'] as const).find((key) =>
    db.fields.some((other) => other.id !== base?.id && other[key].trim().toLowerCase() === input[key].trim().toLowerCase()),
  );
  if (duplicate) return invalid(duplicate, 'DUPLICATE', 409);
  const choice = input.field_type === 'SINGLE_CHOICE' || input.field_type === 'MULTI_CHOICE';
  if (!choice && input.options?.length) return invalid('options', 'NOT_FOR_TYPE');
  if (choice && !input.options?.length) return invalid('options', 'INVALID_VALUE');
  const options = (input.options ?? []).map((option) => ({ id: option.id ?? `opt-${++optionSequence}`, label_ar: option.label_ar, label_en: option.label_en }));
  if (base) {
    const kept = new Set(options.map((option) => option.id));
    const held = base.options.some(
      (option) => !kept.has(option.id) && [...db.values.values()].some((own) => own.get(base.id)?.value.option_ids?.includes(option.id)),
    );
    if (held) return invalid('options', 'OPTION_IN_USE', 409);
  }
  return {
    id: base?.id ?? fieldId(++sequence),
    field_type: input.field_type,
    category: input.category,
    label_ar: input.label_ar.trim(),
    label_en: input.label_en.trim(),
    required: input.required ?? false,
    position: input.position ?? Math.max(0, ...db.fields.map((field) => field.position)) + 1,
    options,
    archived: base?.archived ?? false,
    value_count: 0,
    version: (base?.version ?? 0) + 1,
  };
}

/** The file part of one employee. */
export function employeeFields(db: CustomFieldsDb, employeeId: string): EmployeeCustomFields {
  const own = db.values.get(employeeId);
  const items = ordered(db)
    .filter((field) => !field.archived && mayReadField(db, field))
    .map((field) => ({
      field_id: field.id,
      field_type: field.field_type,
      category: field.category,
      label_ar: field.label_ar,
      label_en: field.label_en,
      required: field.required,
      position: field.position,
      options: field.options,
      value: own?.get(field.id)?.value ?? null,
      version: own?.get(field.id)?.version ?? 0,
    }));
  return { items, missing_required: items.filter((item) => item.required && item.value === null).map((item) => item.field_id) };
}

/** `custom_columns` / `custom_filters` of the list: a personal field without the right is 403, an unknown one 400. */
export function readListFields(db: CustomFieldsDb, params: URLSearchParams): { columns: string[]; conditions: CustomFieldCondition[] } | Response {
  const columns = (params.get('custom_columns') ?? '').split(',').filter(Boolean);
  let conditions: CustomFieldCondition[];
  try {
    conditions = JSON.parse(params.get('custom_filters') || '[]') as CustomFieldCondition[];
  } catch {
    return invalid('custom_filters', 'INVALID_FORMAT');
  }
  for (const [index, id] of [...columns, ...conditions.map((condition) => condition.field_id)].entries()) {
    const field = db.fields.find((one) => one.id === id && !one.archived);
    const where = index < columns.length ? 'custom_columns' : `custom_filters[${index - columns.length}].field_id`;
    if (!field) return invalid(where, 'NOT_FOUND');
    if (!mayReadField(db, field)) return forbidden();
  }
  return { columns, conditions };
}

/** Whether one employee meets every condition. */
export function meetsConditions(db: CustomFieldsDb, employeeId: string, conditions: readonly CustomFieldCondition[]): boolean {
  const own = db.values.get(employeeId);
  return conditions.every((condition) => {
    const value = own?.get(condition.field_id)?.value;
    switch (condition.test) {
      case 'SET':
        return Boolean(value);
      case 'NOT_SET':
        return !value;
      case 'CONTAINS':
        return Boolean(value?.text?.toLowerCase().includes((condition.text ?? '').toLowerCase()));
      case 'IS':
        return value?.yes === condition.yes;
      case 'ANY_OF':
        return Boolean(value?.option_ids?.some((id) => condition.option_ids?.includes(id)));
      case 'BETWEEN': {
        if (value?.number != null) {
          const n = Number(value.number);
          return (condition.number_from == null || n >= Number(condition.number_from)) && (condition.number_to == null || n <= Number(condition.number_to));
        }
        if (value?.date) return (!condition.date_from || value.date >= condition.date_from) && (!condition.date_to || value.date <= condition.date_to);
        return false;
      }
    }
  });
}

/** `custom_values` of one listed employee, in the order asked. */
export function customValues(db: CustomFieldsDb, employeeId: string, columns: readonly string[]) {
  return columns.map((id) => ({ field_id: id, value: db.values.get(employeeId)?.get(id)?.value ?? null }));
}

export function createCustomFieldsHandlers(db: CustomFieldsDb, isEmployee: (id: string) => boolean): RequestHandler[] {
  const find = (id: unknown) => db.fields.find((field) => field.id === id);
  const stale = () => invalid('expected_version', 'STALE_VERSION', 409);
  return [
    http.get('*/v1/people/custom-fields', ({ request }) => {
      const all = new URL(request.url).searchParams.get('include_archived') === 'true';
      return HttpResponse.json({ items: ordered(db).filter((field) => all || !field.archived).map((field) => shown(db, field)) });
    }),
    http.post('*/v1/people/custom-fields', async ({ request }) => {
      const input = (await request.json()) as CustomFieldInput;
      if (!mayWriteField(db, input)) return forbidden();
      const field = checked(db, input, null);
      if (field instanceof Response) return field;
      db.fields.push(field);
      return HttpResponse.json(shown(db, field), { status: 201 });
    }),
    http.put('*/v1/people/custom-fields/:id', async ({ params, request }) => {
      const base = find(params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      const input = (await request.json()) as CustomFieldUpdate;
      if (input.expected_version !== base.version) return stale();
      if (!mayWriteField(db, base)) return forbidden();
      if (input.field_type !== base.field_type) return invalid('field_type', 'TYPE_LOCKED');
      if (input.category !== base.category) return invalid('category', 'CATEGORY_LOCKED');
      const field = checked(db, input, base);
      if (field instanceof Response) return field;
      db.fields = db.fields.map((one) => (one.id === base.id ? field : one));
      return HttpResponse.json(shown(db, field));
    }),
    http.delete('*/v1/people/custom-fields/:id', ({ params, request }) => {
      const base = find(params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      if (Number(new URL(request.url).searchParams.get('expected_version')) !== base.version) return stale();
      if (!mayWriteField(db, base)) return forbidden();
      if (holders(db, base.id) === 0) {
        db.fields = db.fields.filter((one) => one.id !== base.id);
        return HttpResponse.json({ result: 'DELETED' });
      }
      Object.assign(base, { archived: true, version: base.version + 1 });
      return HttpResponse.json({ result: 'ARCHIVED' });
    }),
    http.post('*/v1/people/custom-fields/:id/restore', ({ params, request }) => {
      const base = find(params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      if (Number(new URL(request.url).searchParams.get('expected_version')) !== base.version) return stale();
      if (!mayWriteField(db, base)) return forbidden();
      Object.assign(base, { archived: false, version: base.version + 1 });
      return HttpResponse.json(shown(db, base));
    }),
    http.get('*/v1/people/employees/:id/custom-fields', ({ params }) =>
      isEmployee(String(params.id)) ? HttpResponse.json(employeeFields(db, String(params.id))) : errorBody(404, 'NOT_FOUND'),
    ),
    http.put('*/v1/people/employees/:id/custom-fields', async ({ params, request }) => {
      const employee = String(params.id);
      if (!isEmployee(employee)) return errorBody(404, 'NOT_FOUND');
      const { values } = (await request.json()) as CustomFieldValuesInput;
      for (const [index, input] of values.entries()) {
        const field = find(input.field_id);
        if (!field || field.archived) return invalid(`values[${index}].field_id`, 'NOT_FOUND');
        if (!mayWriteField(db, field) || !mayReadField(db, field)) return forbidden();
        const version = db.values.get(employee)?.get(field.id)?.version ?? 0;
        if (input.expected_version != null && input.expected_version !== version) return invalid(`values[${index}].expected_version`, 'STALE_VERSION', 409);
        if (input.value === null && field.required) return invalid(`values[${index}].value`, 'REQUIRED');
      }
      for (const input of values) setValue(db, employee, input.field_id, input.value ?? null);
      return HttpResponse.json(employeeFields(db, employee));
    }),
  ];
}
