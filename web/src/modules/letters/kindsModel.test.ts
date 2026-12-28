import { describe, expect, it } from 'vitest';
import {
  type KindForm,
  builtinFields,
  codeFromName,
  companyFields,
  fieldGroups,
  keyFromLabel,
  kindForm,
  kindPatch,
  knownKeys,
  newQuestion,
  protectedIn,
  refusals,
  validateKind,
  validateWording,
} from './kindsModel';
import type { LetterKind, LetterPlaceholder } from './lettersTypes';

const row = (key: string, cls: LetterPlaceholder['class'], date = false): LetterPlaceholder => ({ key, class: cls, date, description_ar: 'وصف', description_en: 'text' });
const CATALOG = [row('letter.date', 'LETTER', true), row('salary.total', 'PAY'), row('employee.name', 'EMPLOYEE'), row('employee.birth', 'PERSONAL', true)];

const KIND: LetterKind = {
  code: 'co_training',
  origin: 'COMPANY',
  name_ar: 'خطاب تدريب',
  name_en: 'Training letter',
  enabled: true,
  self_service: true,
  audience: { role_codes: ['employee'] },
  needs_addressee: false,
  needs_purpose: false,
  // The server leaves `options` out for a text question.
  answer_fields: [{ key: 'course', label_ar: 'الدورة', label_en: 'Course', type: 'TEXT', required: true }],
  date_style: 'BOTH',
  field_classes: [],
  versions: { ar: 1, en: 1 },
};

describe('fields of a wording', () => {
  it('knows both forms of a date and the questions, for a company letter only', () => {
    expect(knownKeys(companyFields(CATALOG, KIND.answer_fields))).toEqual([
      'letter.date', 'letter.date.gregorian', 'letter.date.hijri', 'salary.total', 'employee.name',
      'employee.birth', 'employee.birth.gregorian', 'employee.birth.hijri', 'request.course',
    ]);
    expect(knownKeys(builtinFields([{ key: 'letter.date', description: '' }, { key: 'gender:…|…', description: '' }], CATALOG))).toEqual(['letter.date']);
  });

  it('groups by class in a fixed order, without a class the reader may not see', () => {
    const fields = companyFields(CATALOG, KIND.answer_fields);
    expect(fieldGroups(fields, () => true).map((group) => group.cls)).toEqual(['EMPLOYEE', 'PAY', 'PERSONAL', 'LETTER', 'REQUEST']);
    expect(fieldGroups(fields, (cls) => cls !== 'PAY').map((group) => group.cls)).toEqual(['EMPLOYEE', 'PERSONAL', 'LETTER', 'REQUEST']);
  });

  it('names the protected classes a text prints, also through a date form', () => {
    const fields = companyFields(CATALOG, []);
    expect(protectedIn('{{employee.name}} {{letter.date}}', fields)).toEqual([]);
    expect(protectedIn('{{employee.birth.hijri}} {{ salary.total }}', fields)).toEqual(['PAY', 'PERSONAL']);
  });

  it('checks every part of a wording', () => {
    expect(validateWording({ title: ' ', header: '{{no}}', body: 'x'.repeat(8001), footer: '' }, [], 'templates.ar.')).toEqual({
      'templates.ar.title': 'refusal.required',
      'templates.ar.header': 'refusal.unknown',
      'templates.ar.body': 'refusal.tooLong',
    });
  });
});

describe('the kind form', () => {
  it('makes a code and a key from English words', () => {
    expect(codeFromName('Training letter (2)')).toBe('co_training_letter_2');
    expect(codeFromName('خطاب')).toBe('co_');
    expect(codeFromName('a'.repeat(60))).toHaveLength(30);
    expect(keyFromLabel('2nd Course name?')).toBe('nd_course_name');
    expect(keyFromLabel(`${'a'.repeat(30)} bcd`)).toMatch(/^[a-z][a-z0-9_]{0,30}$/);
  });

  it('checks the questions at the paths of the server', () => {
    const form: KindForm = {
      ...kindForm(KIND),
      questions: [
        { ...newQuestion(), key: 'a', label_ar: 'س', label_en: 'q' },
        { ...newQuestion(), key: 'a', label_ar: '', label_en: 'q', type: 'CHOICE', options: ' \n' },
        { ...newQuestion(), key: '1x', label_ar: 'س', label_en: 'q' },
      ],
    };
    expect(validateKind(form, KIND, CATALOG)).toEqual({
      'answer_fields[1].label_ar': 'refusal.required',
      'answer_fields[1].key': 'refusal.duplicateKey',
      'answer_fields[1].options': 'refusal.options',
      'answer_fields[2].key': 'refusal.key',
    });
  });

  it('sends only what changed, and never the audience', () => {
    const form = kindForm(KIND);
    expect(kindPatch(KIND, form)).toEqual({});
    expect(kindPatch(KIND, { ...form, name_en: 'Course letter ', self_service: false })).toEqual({ name_en: 'Course letter', self_service: false });
    expect(kindPatch(KIND, { ...form, questions: [] })).toEqual({ answer_fields: [] });
    // The fixed parts of a built-in letter are never sent.
    expect(kindPatch({ ...KIND, origin: 'BUILTIN' }, { ...form, name_en: 'X', date_style: 'HIJRI', questions: [], needs_purpose: true })).toEqual({ needs_purpose: true });
  });

  it('puts the refusals of the server into words, by field', () => {
    const details = [
      { field: 'code', code: 'DUPLICATE' },
      { field: 'answer_fields', code: 'IN_USE' },
      { field: 'answer_fields[0].key', code: 'DUPLICATE' },
      { field: 'elsewhere', code: 'INVALID' },
    ];
    expect(refusals(details, (field) => field !== 'elsewhere')).toEqual({
      code: 'refusal.duplicateCode',
      answer_fields: 'refusal.inUse',
      'answer_fields[0].key': 'refusal.duplicateKey',
    });
  });
});
