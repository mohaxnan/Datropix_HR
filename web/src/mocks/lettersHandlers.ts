import { todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { companyFields, kindForm, knownKeys, validateQuestions } from '@/modules/letters/kindsModel';
import { ADDRESSEE_MAX, BODY_MAX, NEEDS_ADDRESSEE, NEEDS_PURPOSE, PURPOSE_MAX, TITLE_MAX, placeholderTokens, unknownPlaceholders } from '@/modules/letters/lettersModel';
import {
  type AnswerField,
  LETTER_LANGUAGES,
  LETTER_TYPES,
  type LetterKind,
  type LetterKindInput,
  type LetterKindPatch,
  type LetterPlaceholder,
  type LetterPreviewInput,
  type LetterTemplateVersion,
  type PlaceholderClass,
  type TemplateText,
  type Letter,
  type LetterInput,
  type LetterLanguage,
  type LetterTemplate,
  type LetterTemplateInput,
  type LetterType,
  type LetterVerification,
  type Placeholder,
} from '@/modules/letters/lettersTypes';
import { type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/letters/*` (T-0123 contract): list (company or one employee), request
 * (straight to PENDING), detail, PDF (ISSUED only), revoke, templates + placeholders, and the public
 * verification, plus the kinds, versions, field catalog and preview of T-0176 S1. `issueLetter` stands in for the approvals decision + the render job. Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
/** Whoever saves in the mock: a member without a name, as the contract sends it. */
const SAVED_BY = 'c2000000-0000-4000-8000-000000000001';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export const MOCK_PLACEHOLDERS: Placeholder[] = [
  ['employee.name', "Full name in the letter's language (Arabic or English)"],
  ['employee.name_ar', 'Full Arabic name'],
  ['employee.name_en', 'Full English name'],
  ['employee.code', 'Employee code'],
  ['employee.honorific', 'Mr. / Ms. (from the gender)'],
  ['employee.nationality', "Nationality in the letter's language"],
  ['employee.job_title', "Job title in the letter's language"],
  ['employee.hire_date', 'Hire date (DD/MM/YYYY)'],
  ['employee.service_end', 'End of service date'],
  ['employee.contract_type', "Contract type in the letter's language"],
  ['salary.basic', 'Basic salary'],
  ['salary.housing', 'Housing allowance'],
  ['salary.other', 'Other allowances'],
  ['salary.total', 'Total salary'],
  ['company.name', 'Legal entity name'],
  ['letter.addressee', 'The addressee'],
  ['letter.purpose', 'The purpose'],
  ['letter.date', 'Issue date'],
  ['gender:…|…', "Wording by the employee's gender"],
].map(([key, description]) => ({ key: key!, description: description! }));

/** The field catalog (`letters::catalog::FIELDS`, shortened). */
export const MOCK_CATALOG: LetterPlaceholder[] = (
  [
    ['employee.name', 'EMPLOYEE', false, 'الاسم الكامل بلغة الخطاب', "Full name in the letter's language"],
    ['employee.name_ar', 'EMPLOYEE', false, 'الاسم الكامل بالعربية', 'Full Arabic name'],
    ['employee.name_en', 'EMPLOYEE', false, 'الاسم الكامل بالإنجليزية', 'Full English name'],
    ['employee.code', 'EMPLOYEE', false, 'الرقم الوظيفي', 'Employee code'],
    ['employee.honorific', 'EMPLOYEE', false, 'السيد / السيدة حسب الجنس', 'Mr. / Ms. from the gender'],
    ['employee.nationality', 'EMPLOYEE', false, 'الجنسية بلغة الخطاب', "Nationality in the letter's language"],
    ['employee.job_title', 'EMPLOYEE', false, 'المسمى الوظيفي بلغة الخطاب', "Job title in the letter's language"],
    ['employee.hire_date', 'EMPLOYEE', true, 'تاريخ المباشرة', 'Hire date'],
    ['employee.service_end', 'EMPLOYEE', true, 'تاريخ نهاية الخدمة', 'End of service date'],
    ['employee.contract_type', 'EMPLOYEE', false, 'نوع العقد بلغة الخطاب', "Contract type in the letter's language"],
    ['salary.basic', 'PAY', false, 'الراتب الأساسي بالريال', 'Basic salary, SAR with 2 decimals'],
    ['salary.housing', 'PAY', false, 'بدل السكن بالريال', 'Housing allowance, SAR with 2 decimals'],
    ['salary.other', 'PAY', false, 'البدلات الأخرى بالريال', 'Other allowances, SAR with 2 decimals'],
    ['salary.total', 'PAY', false, 'إجمالي الراتب بالريال', 'Basic + housing + other, SAR with 2 decimals'],
    ['company.name', 'COMPANY', false, 'اسم المنشأة بلغة الخطاب', "Name of the employee's legal entity in the letter's language"],
    ['letter.addressee', 'LETTER', false, 'الجهة الموجه إليها الخطاب', 'The addressee given in the request'],
    ['letter.purpose', 'LETTER', false, 'الغرض المذكور في الطلب', 'The purpose given in the request'],
    ['letter.date', 'LETTER', true, 'تاريخ إصدار الخطاب', 'Issue date'],
    ['letter.reference', 'LETTER', false, 'رقم الخطاب المطبوع عليه', 'The reference printed on the letter'],
  ] as const
).map(([key, cls, date, description_ar, description_en]) => ({ key, class: cls, date, description_ar, description_en }));

const AR_TITLES: Record<LetterType, string> = {
  SALARY_CERTIFICATE: 'تعريف بالراتب',
  EXPERIENCE: 'شهادة خبرة',
  NOC: 'خطاب عدم ممانعة',
  EMBASSY: 'خطاب إلى السفارة',
  SALARY_TRANSFER: 'خطاب تحويل راتب',
};

const EN_TITLES: Record<LetterType, string> = {
  SALARY_CERTIFICATE: 'Salary Certificate',
  EXPERIENCE: 'Experience Certificate',
  NOC: 'No Objection Letter',
  EMBASSY: 'Letter to the Embassy',
  SALARY_TRANSFER: 'Salary Transfer Letter',
};

/** The built-in type of a kind code; `undefined` for a company kind (`co_…`). */
const builtinType = (code: string): LetterType | undefined => LETTER_TYPES.find((type) => type === code);

type Problem = { field: string; code: string };

export interface LettersDb {
  people: PeopleDb;
  letters: Letter[];
  templates: LetterTemplate[];
  /** `field_classes` and `versions` are worked out from `versions` when a kind is sent. */
  kinds: LetterKind[];
  versions: LetterTemplateVersion[];
  /** Printed verification code → letter id (the server stores only a hash). */
  codes: Map<string, string>;
  meEmployeeId: string;
  seq: number;
  /** Next verify calls answer 429 while > 0. */
  throttle: number;
}

function template(db: LettersDb, type: LetterType, language: LetterLanguage): LetterTemplate {
  const ar = language === 'AR';
  return {
    id: uuid('c0000000', ++db.seq),
    letter_type: type,
    language,
    title: ar ? AR_TITLES[type] : EN_TITLES[type],
    body: ar
      ? 'إلى: {{letter.addressee}}\n\nتشهد {{company.name}} بأن {{employee.honorific}} {{employee.name}} يعمل لديها بوظيفة {{employee.job_title}} منذ {{employee.hire_date}}.\n\nأُعطي هذا الخطاب بناءً على طلبه دون أدنى مسؤولية على الشركة.'
      : 'To: {{letter.addressee}}\n\n{{company.name}} certifies that {{employee.honorific}} {{employee.name}} works for it as {{employee.job_title}} since {{employee.hire_date}}.\n\nThis letter was issued at their request without any liability on the company.',
    active: true,
    updated_at: T0,
  };
}

type WordingLanguage = LetterTemplateVersion['language'];

function addVersion(db: LettersDb, code: string, language: WordingLanguage, text: TemplateText, by: string | null, at = new Date().toISOString()): LetterTemplateVersion {
  const version: LetterTemplateVersion = {
    id: uuid('c1000000', ++db.seq),
    kind_code: code,
    language,
    version_no: versionsOf(db, code, language).length + 1,
    title: text.title.trim(),
    body: text.body.trim(),
    header: text.header?.trim() ?? '',
    footer: text.footer?.trim() ?? '',
    saved_by_membership_id: by,
    saved_at: at,
  };
  db.versions.push(version);
  return version;
}

/** Newest first. */
const versionsOf = (db: LettersDb, code: string, language: WordingLanguage) =>
  db.versions.filter((version) => version.kind_code === code && version.language === language).reverse();

const textOf = (version: LetterTemplateVersion | undefined) => (version ? [version.header, version.title, version.body, version.footer].join('\n') : '');

function kindView(db: LettersDb, kind: LetterKind): LetterKind {
  const [ar, en] = [versionsOf(db, kind.code, 'AR')[0], versionsOf(db, kind.code, 'EN')[0]];
  const classes = new Set<PlaceholderClass>();
  for (const key of placeholderTokens(`${textOf(ar)}\n${textOf(en)}`)) {
    if (key.startsWith('request.')) classes.add('REQUEST');
    const field = MOCK_CATALOG.find((item) => key === item.key || (item.date && [`${item.key}.gregorian`, `${item.key}.hijri`].includes(key)));
    if (field) classes.add(field.class);
  }
  return { ...kind, field_classes: [...classes], versions: { ar: ar?.version_no ?? null, en: en?.version_no ?? null } };
}

function newKind(code: string, origin: LetterKind['origin'], name_ar: string, name_en: string, extra: Partial<LetterKind> = {}): LetterKind {
  return {
    code,
    origin,
    name_ar,
    name_en,
    enabled: true,
    self_service: true,
    audience: null,
    needs_addressee: false,
    needs_purpose: false,
    answer_fields: [],
    date_style: 'COMPANY',
    field_classes: [],
    versions: { ar: null, en: null },
    ...extra,
  };
}

/** The five built-in kinds with version 1 written by the system, and one company kind. */
function seedKinds(db: LettersDb) {
  for (const type of LETTER_TYPES) {
    db.kinds.push(newKind(type, 'BUILTIN', AR_TITLES[type], EN_TITLES[type], { needs_addressee: NEEDS_ADDRESSEE.has(type), needs_purpose: NEEDS_PURPOSE.has(type), date_style: 'GREGORIAN' }));
    for (const item of db.templates.filter((candidate) => candidate.letter_type === type)) addVersion(db, type, item.language, item, null, T0);
  }
  db.kinds.push(
    newKind('co_parking', 'COMPANY', 'خطاب موقف سيارة', 'Parking letter', {
      answer_fields: [{ key: 'plate', label_ar: 'رقم اللوحة', label_en: 'Plate number', type: 'TEXT', options: [], required: true }],
    }),
  );
  addVersion(db, 'co_parking', 'AR', { title: 'خطاب موقف سيارة', body: 'نأمل تخصيص موقف لسيارة {{employee.name}} رقم {{request.plate}}.' }, null, T0);
  addVersion(db, 'co_parking', 'EN', { title: 'Parking letter', body: 'Please assign a parking place to {{employee.name}}, plate {{request.plate}}.' }, null, T0);
}

/** `kinds::text_problems`: the checks of one wording, `prefix` before each field. */
function textProblems(prefix: string, text: TemplateText, questions: readonly AnswerField[]): Problem[] {
  const known = knownKeys(companyFields(MOCK_CATALOG, questions));
  return ([['title', TITLE_MAX, 1], ['body', BODY_MAX, 1], ['header', 500, 0], ['footer', 500, 0]] as const).flatMap(([part, max, min]) => {
    const value = (text[part] ?? '').trim();
    return [
      ...(value.length < min || value.length > max ? [{ field: prefix + part, code: 'OUT_OF_RANGE' }] : []),
      ...(unknownPlaceholders(value, known).length > 0 ? [{ field: prefix + part, code: 'UNKNOWN_PLACEHOLDER' }] : []),
    ];
  });
}

/** `kinds::answer_field_problems`. */
function questionProblems(fields: readonly AnswerField[]): Problem[] {
  const forms = kindForm(newKind('co_x', 'COMPANY', '', '', { answer_fields: [...fields] })).questions;
  return [
    ...(fields.length > 5 ? [{ field: 'answer_fields', code: 'TOO_MANY' }] : []),
    ...Object.entries(validateQuestions(forms)).map(([field, key]) => ({ field, code: key === 'refusal.duplicateKey' ? 'DUPLICATE' : 'INVALID' })),
  ];
}

const nameProblems = (input: { name_ar?: string | null; name_en?: string | null }): Problem[] =>
  (['name_ar', 'name_en'] as const).flatMap((field) => {
    const name = input[field];
    return typeof name === 'string' && (!name.trim() || name.trim().length > 120) ? [{ field, code: 'OUT_OF_RANGE' }] : [];
  });

function build(db: LettersDb, employeeId: string, input: LetterInput, status: Letter['status']): Letter {
  const n = ++db.seq;
  const type = builtinType(input.letter_type);
  const letter: Letter = {
    id: uuid('b0000000', n),
    reference: `HR-${(0x1a2b3c00 + n).toString(16).toUpperCase()}`,
    employee_id: employeeId,
    letter_type: input.letter_type,
    kind_name_ar: type ? AR_TITLES[type] : input.letter_type,
    kind_name_en: type ? EN_TITLES[type] : input.letter_type,
    language: input.language,
    addressee: input.addressee ?? null,
    purpose: input.purpose ?? null,
    answers: input.answers ?? {},
    status,
    approval_request_id: uuid('b1000000', n),
    template_version_no: null,
    letter_number: null,
    pdf_available: false,
    failure_code: null,
    issued_on: null,
    issued_at: null,
    decided_at: null,
    revoked_at: null,
    created_at: T0,
  };
  db.letters.push(letter);
  if (status === 'ISSUED') issue(db, letter);
  return letter;
}

function issue(db: LettersDb, letter: Letter) {
  Object.assign(letter, { status: 'ISSUED', issued_on: todayCivilDate(), issued_at: T0, decided_at: T0, template_version_no: 1, pdf_available: true });
  // Synthetic code: a fixed pattern per letter (Crockford base32 letters only).
  const code = `TEST-${letter.reference.slice(3, 7)}-${letter.reference.slice(7, 11)}-0000`.toUpperCase();
  db.codes.set(code, letter.id);
}

/** The approvals decision (approved) + the render job: the letter becomes ISSUED with a code. */
export function issueLetter(db: LettersDb, letterId: string): string | null {
  const letter = db.letters.find((candidate) => candidate.id === letterId);
  if (letter?.status !== 'PENDING') return null;
  issue(db, letter);
  return codeOf(db, letterId);
}

export function codeOf(db: LettersDb, letterId: string): string | null {
  for (const [code, id] of db.codes) if (id === letterId) return code;
  return null;
}

/** Seeds: an issued salary certificate for "me" (employee 1), a pending embassy letter for employee 2, an issued NOC for employee 3. */
export function createLettersDb({ people = createPeopleDb(), withLetters = true }: { people?: PeopleDb; withLetters?: boolean } = {}): LettersDb {
  const db: LettersDb = {
    people,
    letters: [],
    templates: [],
    kinds: [],
    versions: [],
    codes: new Map(),
    meEmployeeId: people.employees[0]?.id ?? '',
    seq: 0,
    throttle: 0,
  };
  for (const type of LETTER_TYPES) for (const language of LETTER_LANGUAGES) db.templates.push(template(db, type, language));
  seedKinds(db);
  const [first, second, third] = people.employees;
  if (!withLetters || !first || !second || !third) return db;
  build(db, first.id, { letter_type: 'SALARY_CERTIFICATE', language: 'AR' }, 'ISSUED');
  build(db, second.id, { letter_type: 'EMBASSY', language: 'EN', addressee: 'Embassy of Testland' }, 'PENDING');
  build(db, third.id, { letter_type: 'NOC', language: 'AR', purpose: 'عمل إضافي' }, 'ISSUED');
  return db;
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

/** A tiny but real PDF header, enough for a Blob download in tests and the demo. */
const PDF_BYTES = new TextEncoder().encode('%PDF-1.7\n% synthetic letter\n%%EOF\n');

export function createLettersHandlers(db: LettersDb): RequestHandler[] {
  const find = (id: string) => db.letters.find((letter) => letter.id === id);
  return [
    http.get('*/v1/letters/templates', () => HttpResponse.json({ items: db.templates, placeholders: MOCK_PLACEHOLDERS })),
    http.put('*/v1/letters/templates/:type/:language', async ({ params, request }) => {
      const item = db.templates.find((candidate) => candidate.letter_type === params.type && candidate.language === params.language);
      if (!item) return error(404, 'NOT_FOUND');
      const input = (await request.json()) as LetterTemplateInput;
      const known = MOCK_PLACEHOLDERS.map((placeholder) => placeholder.key);
      const problems: Array<{ field: string; code: string }> = [];
      if (!input.title.trim() || input.title.length > TITLE_MAX) problems.push({ field: 'title', code: 'OUT_OF_RANGE' });
      if (!input.body.trim() || input.body.length > BODY_MAX) problems.push({ field: 'body', code: 'OUT_OF_RANGE' });
      if (unknownPlaceholders(input.title, known).length > 0) problems.push({ field: 'title', code: 'UNKNOWN_PLACEHOLDER' });
      if (unknownPlaceholders(input.body, known).length > 0) problems.push({ field: 'body', code: 'UNKNOWN_PLACEHOLDER' });
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      Object.assign(item, { title: input.title, body: input.body, active: input.active, updated_at: new Date().toISOString() });
      addVersion(db, item.letter_type, item.language, item, SAVED_BY);
      return HttpResponse.json(item);
    }),
    http.get('*/v1/letters/kinds', () => HttpResponse.json({ items: db.kinds.map((kind) => kindView(db, kind)) })),
    http.post('*/v1/letters/kinds', async ({ request }) => {
      const input = (await request.json()) as LetterKindInput;
      const problems = [
        ...(/^co_[a-z0-9_]{1,27}$/.test(input.code) ? [] : [{ field: 'code', code: 'INVALID' }]),
        ...nameProblems(input),
        ...questionProblems(input.answer_fields),
        ...textProblems('templates.ar.', input.templates.ar, input.answer_fields),
        ...textProblems('templates.en.', input.templates.en, input.answer_fields),
      ];
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      if (db.kinds.some((kind) => kind.code === input.code)) return error(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
      const { templates, code, name_ar, name_en, ...rest } = input;
      const kind = newKind(code, 'COMPANY', name_ar, name_en, { ...rest, audience: rest.audience ?? null });
      db.kinds.push(kind);
      addVersion(db, code, 'AR', templates.ar, SAVED_BY);
      addVersion(db, code, 'EN', templates.en, SAVED_BY);
      return HttpResponse.json(kindView(db, kind), { status: 201 });
    }),
    http.patch('*/v1/letters/kinds/:code', async ({ params, request }) => {
      const kind = db.kinds.find((candidate) => candidate.code === params.code);
      if (!kind) return error(404, 'NOT_FOUND');
      const patch = (await request.json()) as LetterKindPatch;
      const problems = [...nameProblems(patch), ...questionProblems(patch.answer_fields ?? [])];
      if (kind.origin === 'BUILTIN') {
        for (const field of ['name_ar', 'name_en', 'answer_fields', 'date_style'] as const) if (field in patch) problems.push({ field, code: 'BUILTIN' });
      }
      if (patch.answer_fields) {
        const kept = patch.answer_fields.map((field) => `request.${field.key}`);
        const used = LETTER_LANGUAGES.flatMap((language) => placeholderTokens(textOf(versionsOf(db, kind.code, language)[0])));
        if (used.some((key) => key.startsWith('request.') && !kept.includes(key))) problems.push({ field: 'answer_fields', code: 'IN_USE' });
      }
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      Object.assign(kind, patch);
      return HttpResponse.json(kindView(db, kind));
    }),
    http.put('*/v1/letters/kinds/:code/templates/:language', async ({ params, request }) => {
      const kind = db.kinds.find((candidate) => candidate.code === params.code);
      if (!kind) return error(404, 'NOT_FOUND');
      if (kind.origin === 'BUILTIN') return error(409, 'CONFLICT', [{ field: 'code', code: 'BUILTIN' }]);
      const text = (await request.json()) as TemplateText;
      const problems = textProblems('', text, kind.answer_fields);
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      return HttpResponse.json(addVersion(db, kind.code, params.language as LetterLanguage, text, SAVED_BY));
    }),
    http.get('*/v1/letters/kinds/:code/templates/:language/versions', ({ params }) =>
      db.kinds.some((kind) => kind.code === params.code)
        ? HttpResponse.json({ items: versionsOf(db, String(params.code), params.language as LetterLanguage) })
        : error(404, 'NOT_FOUND'),
    ),
    http.get('*/v1/letters/placeholders', () => HttpResponse.json({ items: MOCK_CATALOG, gender_switch: 'gender:…|…' })),
    http.post('*/v1/letters/preview', async ({ request }) => {
      const input = (await request.json()) as LetterPreviewInput;
      const kind = db.kinds.find((candidate) => candidate.code === input.kind_code);
      if (input.kind_code && !kind) return error(404, 'NOT_FOUND');
      const questions = input.answer_fields ?? kind?.answer_fields ?? [];
      const problems = [...questionProblems(questions), ...textProblems('', input, questions)];
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      return new HttpResponse(PDF_BYTES, { status: 200, headers: { 'content-type': 'application/pdf' } });
    }),
    http.get('*/v1/letters/verify/:code', ({ params }) => {
      if (db.throttle > 0) {
        db.throttle -= 1;
        return error(429, 'RATE_LIMITED');
      }
      const code = String(params.code).toUpperCase().replace(/[^0-9A-Z]/g, '');
      const id = [...db.codes].find(([known]) => known.replace(/-/g, '') === code)?.[1];
      const letter = id ? find(id) : undefined;
      const body: LetterVerification =
        letter && (letter.status === 'ISSUED' || letter.status === 'REVOKED')
          ? { valid: letter.status === 'ISSUED', letter_type: builtinType(letter.letter_type) ?? null, issued_on: letter.issued_on }
          : { valid: false, letter_type: null, issued_on: null };
      return HttpResponse.json(body);
    }),
    http.get('*/v1/letters', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const status = query.get('status');
      const employee = query.get('employee_id');
      const items = [...db.letters].reverse().filter((letter) => (!status || letter.status === status) && (!employee || letter.employee_id === employee));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/letters', async ({ request }) => {
      const input = (await request.json()) as LetterInput;
      const employeeId = input.employee_id ?? db.meEmployeeId;
      const employee = db.people.employees.find((candidate) => candidate.id === employeeId);
      if (!employee) return error(422, 'VALIDATION_FAILED', [{ field: 'employee_id', code: input.employee_id ? 'NOT_FOUND' : 'NOT_LINKED' }]);
      if (employee.status !== 'ACTIVE') return error(422, 'VALIDATION_FAILED', [{ field: 'employee_id', code: 'INACTIVE' }]);
      const problems: Array<{ field: string; code: string }> = [];
      const addressee = input.addressee?.trim() ?? '';
      const purpose = input.purpose?.trim() ?? '';
      const type = builtinType(input.letter_type);
      if (addressee.length > ADDRESSEE_MAX) problems.push({ field: 'addressee', code: 'TOO_LONG' });
      else if (type && NEEDS_ADDRESSEE.has(type) && !addressee) problems.push({ field: 'addressee', code: 'REQUIRED' });
      if (purpose.length > PURPOSE_MAX) problems.push({ field: 'purpose', code: 'TOO_LONG' });
      else if (type && NEEDS_PURPOSE.has(type) && !purpose) problems.push({ field: 'purpose', code: 'REQUIRED' });
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      if (db.kinds.some((kind) => kind.code === input.letter_type && !kind.enabled)) return error(422, 'VALIDATION_FAILED', [{ field: 'letter_type', code: 'KIND_OFF' }]);
      const tpl = db.templates.find((candidate) => candidate.letter_type === input.letter_type && candidate.language === input.language);
      if (!tpl?.active) return error(422, 'VALIDATION_FAILED', [{ field: 'letter_type', code: 'TEMPLATE_INACTIVE' }]);
      return HttpResponse.json(build(db, employeeId, { ...input, addressee: addressee || null, purpose: purpose || null }, 'PENDING'), { status: 201 });
    }),
    http.get('*/v1/letters/:letterId', ({ params }) => {
      const letter = find(String(params.letterId));
      return letter ? HttpResponse.json(letter) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/letters/:letterId/pdf', ({ params }) => {
      const letter = find(String(params.letterId));
      if (!letter) return error(404, 'NOT_FOUND');
      if (letter.status === 'REVOKED') return error(409, 'CONFLICT', [{ field: 'status', code: 'REVOKED' }]);
      if (letter.status !== 'ISSUED') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_ISSUED' }]);
      return new HttpResponse(PDF_BYTES, {
        status: 200,
        headers: { 'content-type': 'application/pdf', 'content-disposition': `attachment; filename="${letter.reference}.pdf"` },
      });
    }),
    http.post('*/v1/letters/:letterId/revoke', ({ params }) => {
      const letter = find(String(params.letterId));
      if (!letter) return error(404, 'NOT_FOUND');
      if (letter.status !== 'ISSUED') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_ISSUED' }]);
      Object.assign(letter, { status: 'REVOKED', revoked_at: new Date().toISOString(), pdf_available: false });
      return HttpResponse.json(letter);
    }),
  ];
}
