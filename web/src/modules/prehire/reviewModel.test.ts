import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import type { PrehireFormField, PrehireReview, PrehireSectionReview } from './prehireApi';
import { CATALOGUE } from './prehireModel';
import {
  DRAFT_CODES,
  PRIVATE_CODES,
  compareWithDraft,
  isPrivateSection,
  lookOf,
  needsReload,
  onlyCodes,
  publishDraftProblems,
  publishNeedsPersonalWrite,
  readProblem,
  reviewRefusal,
  validateReason,
} from './reviewModel';

// T-0264 S2: the rules of HR's review, mirroring `people::prehire::review`.

const failure = (status: 'denied' | 'error', code: string, details: Array<{ field: string; code: string }> = []): ApiFailure => ({
  kind: status,
  code,
  requestId: null,
  details,
});

const field = (code: string): PrehireFormField => ({ code, section: CATALOGUE.find((one) => one.code === code)!.section, required: false });

function review({ codes, accepted }: { codes: string[]; accepted: PrehireSectionReview['section'][] }): PrehireReview {
  const fields = codes.map(field);
  const sections = [...new Set(fields.map((one) => one.section))];
  return {
    space: { fields, sections } as unknown as PrehireReview['space'],
    draft_version: 1,
    submitted: {},
    reviewed: {},
    draft: {},
    sections: sections.map((section) => ({ section, accepted: accepted.includes(section), edited: false, changed_fields: [] })),
  };
}

describe('the field lists of the server', () => {
  it('are catalogue codes, and no private field is a draft field', () => {
    const catalogue = new Set(CATALOGUE.map(({ code }) => code as string));
    for (const code of [...PRIVATE_CODES, ...DRAFT_CODES]) expect(catalogue.has(code)).toBe(true);
    for (const code of PRIVATE_CODES) expect(DRAFT_CODES.has(code)).toBe(false);
    expect(PRIVATE_CODES.size).toBe(5);
    expect(DRAFT_CODES.size).toBe(16);
  });

  it('mark PERSONAL private only with the personal e-mail on the form', () => {
    expect(isPrivateSection([field('first_name_ar'), field('mobile')], 'PERSONAL')).toBe(false);
    expect(isPrivateSection([field('first_name_ar'), field('personal_email')], 'PERSONAL')).toBe(true);
    expect(isPrivateSection([field('iban')], 'BANK')).toBe(false);
    expect(isPrivateSection([field('dependants')], 'DEPENDANTS')).toBe(true);
  });
});

describe('what publishing needs', () => {
  it('asks the personal write right for accepted home data, contacts or family, and PERSONAL with the e-mail', () => {
    expect(publishNeedsPersonalWrite(review({ codes: ['first_name_ar', 'iban'], accepted: ['PERSONAL', 'BANK'] }))).toBe(false);
    expect(publishNeedsPersonalWrite(review({ codes: ['first_name_ar', 'personal_email'], accepted: ['PERSONAL'] }))).toBe(true);
    expect(publishNeedsPersonalWrite(review({ codes: ['first_name_ar', 'personal_email'], accepted: [] }))).toBe(false);
    expect(publishNeedsPersonalWrite(review({ codes: ['national_address'], accepted: ['ADDRESS'] }))).toBe(true);
    expect(publishNeedsPersonalWrite(review({ codes: ['emergency_contacts'], accepted: ['EMERGENCY_CONTACTS'] }))).toBe(true);
    expect(publishNeedsPersonalWrite(review({ codes: ['qualifications'], accepted: ['EDUCATION'] }))).toBe(false);
  });

  it('names the draft fields a refused publish lacks, and nothing for other refusals', () => {
    expect(publishDraftProblems(failure('error', 'VALIDATION_FAILED', [{ field: 'hire_date', code: 'REQUIRED' }]))).toEqual({ hire_date: 'people:form.error.required' });
    expect(publishDraftProblems(failure('error', 'CONFLICT', [{ field: 'employee_code', code: 'DUPLICATE' }]))).toEqual({ employee_code: 'people:form.error.duplicate' });
    expect(publishDraftProblems(failure('error', 'CONFLICT', [{ field: 'version', code: 'CHANGED' }]))).toEqual({});
  });
});

describe('a section and the draft', () => {
  it('says how a section stands', () => {
    const one = { section: 'BANK' as const, changed_fields: [] };
    expect(lookOf({ ...one, accepted: false, edited: false })).toBe('OPEN');
    expect(lookOf({ ...one, accepted: true, edited: false })).toBe('ACCEPTED');
    expect(lookOf({ ...one, accepted: true, edited: true })).toBe('ACCEPTED_EDITED');
    expect(lookOf({ ...one, accepted: false, edited: true })).toBe('EDITED');
  });

  it('compares the published value with the draft: an empty one keeps the draft value', () => {
    const base = review({ codes: ['first_name_ar', 'mobile', 'iban', 'personal_email'], accepted: [] });
    const compared = { ...base, reviewed: { first_name_ar: 'جديد', mobile: '  ', iban: 'SA1' }, draft: { first_name_ar: 'قديم', mobile: '0500000001', iban: 'SA1' } };
    expect(compareWithDraft(compared, 'first_name_ar')).toBe('DIFFERENT');
    expect(compareWithDraft(compared, 'mobile')).toBe('KEPT');
    expect(compareWithDraft(compared, 'iban')).toBe('SAME');
    expect(compareWithDraft(compared, 'second_name_ar')).toBe('NONE');
    expect(compareWithDraft(compared, 'personal_email')).toBeNull();
  });

  it('sends every field of the section, empty ones as null', () => {
    expect(onlyCodes({ iban: 'SA1', mobile: '05' }, ['iban', 'passport_number'])).toEqual({ iban: 'SA1', passport_number: null });
  });
});

describe('refusals in words', () => {
  it('reads why the review cannot be shown', () => {
    expect(readProblem(failure('error', 'CONFLICT', [{ field: 'space', code: 'NOT_SUBMITTED' }]), null)).toBe('NOT_SUBMITTED');
    expect(readProblem(failure('error', 'NOT_FOUND'), null)).toBe('GONE');
    expect(readProblem(failure('denied', 'FORBIDDEN'), true)).toBe('PERSONAL_READ');
    expect(readProblem(failure('denied', 'FORBIDDEN'), false)).toBe('EMPLOYEE_WRITE');
    expect(readProblem(failure('error', 'INTERNAL'), null)).toBeNull();
  });

  it('maps every code the review calls answer, and which ones need a new reading', () => {
    const cases: Array<[ApiFailure, boolean, string]> = [
      [failure('error', 'CONFLICT', [{ field: 'version', code: 'CHANGED' }]), false, 'CHANGED'],
      [failure('error', 'CONFLICT', [{ field: 'version', code: 'DRAFT_CHANGED' }]), false, 'DRAFT_CHANGED'],
      [failure('error', 'CONFLICT', [{ field: 'space', code: 'NOT_SUBMITTED' }]), false, 'NOT_SUBMITTED'],
      [failure('error', 'VALIDATION_FAILED', [{ field: 'section', code: 'NOT_ASKED' }]), false, 'NOT_ASKED'],
      [failure('error', 'VALIDATION_FAILED', [{ field: 'data', code: 'NOT_EDITABLE' }]), false, 'NOT_EDITABLE'],
      [failure('error', 'VALIDATION_FAILED', [{ field: 'data', code: 'TOO_LONG' }]), false, 'TOO_LONG'],
      [failure('denied', 'FORBIDDEN'), true, 'PERSONAL_WRITE'],
      [failure('denied', 'FORBIDDEN'), false, 'EMPLOYEE_WRITE'],
      [failure('error', 'NOT_FOUND'), false, 'GONE'],
    ];
    for (const [problem, personal, expected] of cases) expect(reviewRefusal(problem, { personal })).toBe(expected);
    expect(reviewRefusal(failure('error', 'INTERNAL'), { personal: false })).toBeNull();
    expect(needsReload('CHANGED')).toBe(true);
    expect(needsReload('DRAFT_CHANGED')).toBe(true);
    expect(needsReload('NOT_SUBMITTED')).toBe(true);
    expect(needsReload('PERSONAL_WRITE')).toBe(false);
  });

  it('checks the reason like the server: 1–1000 characters after trimming, counted by code point', () => {
    expect(validateReason('   ')).toBe('REQUIRED');
    expect(validateReason('أضف اسم الأب')).toBeNull();
    expect(validateReason('😀'.repeat(1000))).toBeNull();
    expect(validateReason('a'.repeat(1001))).toBe('TOO_LONG');
  });
});
