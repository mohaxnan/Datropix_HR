import { describe, expect, it } from 'vitest';
import { MOCK_ORG_UNITS } from '@/mocks/peopleData';
import { TYPED_HUNDREDTHS } from '@/test/typedNumbers';
import {
  contractServerErrors,
  contractTotal,
  emptyContractValues,
  halalasToRiyals,
  parseRiyals,
  toContractInput,
  validateContract,
} from './contractForm';
import { documentValues, emptyDocumentValues, switchCalendar, toDocumentInput, validateDocument } from './documentForm';
import { matchNationality, nationalityName, sortedNationalities } from './nationalities';
import { allowedParents, orgServerErrors, toOrgUnitInput, toPositionInput, validateOrgUnit, validatePosition } from './orgForms';

describe('contract form', () => {
  it('turns riyals into integer halalas without floating point', () => {
    expect(parseRiyals('8000')).toBe(800000);
    expect(parseRiyals('8,000.5')).toBe(800050);
    expect(parseRiyals('٨٠٠٠٫٢٥')).toBe(800025);
    expect(parseRiyals('0.1')).toBe(10);
    expect(parseRiyals('12.345')).toBeNull();
    expect(parseRiyals('-5')).toBeNull();
    expect(parseRiyals('abc')).toBeNull();
    expect(halalasToRiyals(800050)).toBe('8000.50');
    expect(halalasToRiyals(800000)).toBe('8000');
  });

  it.each(TYPED_HUNDREDTHS)('a salary typed as %s is read right or refused', (typed, halalas) => {
    for (const field of ['basic_salary', 'housing_allowance', 'other_allowances'] as const) {
      const values = { ...emptyContractValues('2026-01-01'), basic_salary: '9000', [field]: typed };
      expect(validateContract(values)[field]).toBe(halalas === null ? 'people:contractForm.error.money' : undefined);
      if (halalas !== null) expect(toContractInput(values)[field]).toBe(halalas);
      else expect(contractTotal(values)).toBeNull();
    }
  });

  it('checks type/end date, probation, hours and amounts like the server', () => {
    const values = { ...emptyContractValues('2026-01-01'), basic_salary: '9000' };
    expect(values.probation_end_date).toBe('2026-03-31');
    expect(validateContract(values)).toEqual({});

    const fixed = { ...values, contract_type: 'FIXED' };
    expect(validateContract(fixed).end_date).toBe('people:form.error.required');
    expect(validateContract({ ...fixed, end_date: '2025-12-31' }).end_date).toBe('people:contractForm.error.beforeStart');
    expect(validateContract({ ...values, probation_end_date: '2026-07-01' }).probation_end_date).toBe(
      'people:contractForm.error.probationTooLong',
    );
    expect(validateContract({ ...values, probation_end_date: '2026-06-30' })).toEqual({});
    expect(validateContract({ ...values, weekly_hours: '73' }).weekly_hours).toBe('people:contractForm.error.hours');
    expect(validateContract({ ...values, housing_allowance: '1.234' }).housing_allowance).toBe('people:contractForm.error.money');
  });

  it('builds the request body (end date only for FIXED) and the total', () => {
    const values = { ...emptyContractValues('2026-01-01'), basic_salary: '9000.5', housing_allowance: '2250', end_date: '2027-01-01' };
    expect(toContractInput(values)).toEqual({
      contract_type: 'INDEFINITE',
      start_date: '2026-01-01',
      end_date: null,
      probation_end_date: '2026-03-31',
      weekly_hours: 48,
      basic_salary: 900050,
      housing_allowance: 225000,
      other_allowances: 0,
    });
    expect(toContractInput({ ...values, contract_type: 'FIXED' }).end_date).toBe('2027-01-01');
    expect(contractTotal(values)).toBe(1125050);
    expect(contractTotal({ ...values, basic_salary: 'x' })).toBeNull();
    expect(contractServerErrors([{ field: 'end_date', code: 'NOT_ALLOWED' }, { field: 'probation_end_date', code: 'TOO_LONG' }])).toEqual({
      end_date: 'people:form.error.invalid',
      probation_end_date: 'people:contractForm.error.probationTooLong',
    });
    // Its pay changes from a date (T-0278): the sentence says where the new salary is entered.
    expect(contractServerErrors([{ field: 'housing_allowance', code: 'ITEM_OFF' }])).toEqual({ housing_allowance: 'people:contractForm.error.housingOff' });
    expect(contractServerErrors([{ field: 'housing_allowance', code: 'PAY_CHANGED_FROM_DATE' }])).toEqual({ housing_allowance: 'people:contractForm.error.payDated' });
  });
});

describe('identity document form', () => {
  it('validates numbers per type and keeps Hijri dates as written', () => {
    const base = { ...emptyDocumentValues(), document_type: 'IQAMA' as const, number: '1000000001' };
    expect(validateDocument(base).number).toBe('people:form.error.iqama_prefix');
    expect(validateDocument({ ...base, document_type: 'PASSPORT', number: 'a12 345' })).toEqual({});
    expect(validateDocument({ ...base, document_type: 'OTHER', number: 'A/1' }).number).toBe('people:docForm.error.number');

    const hijri = { ...base, number: '2000000001', calendar: 'HIJRI' as const, issue_date: '1445-01-01', expiry_date: '1450-01-01' };
    expect(validateDocument(hijri)).toEqual({});
    expect(validateDocument({ ...hijri, expiry_date: '1440-01-01' }).expiry_date).toBe('people:docForm.error.expiryBeforeIssue');
    expect(validateDocument({ ...hijri, expiry_date: '1450-13-01' }).expiry_date).toBe('people:docForm.error.hijri');
    const body = toDocumentInput(hijri);
    expect(body.expiry_date).toMatchObject({ hijri: '1450-01-01', calendar_source: 'HIJRI' });
    expect(body.expiry_date?.gregorian).toMatch(/^2028-/);
    expect(body.issue_place).toBeNull();
  });

  it('switches typed dates between calendars and edits a stored Hijri document in Hijri', () => {
    const typed = { ...emptyDocumentValues(), issue_date: '2026-01-01', expiry_date: 'oops' };
    const hijri = switchCalendar(typed, 'HIJRI');
    expect(hijri.issue_date).toMatch(/^1447-/);
    expect(hijri.expiry_date).toBe('oops');
    expect(switchCalendar(hijri, 'GREGORIAN').issue_date).toBe('2026-01-01');

    const values = documentValues({
      id: 'd',
      employee_id: 'e',
      document_type: 'NATIONAL_ID',
      number: '1000000001',
      issue_date: { gregorian: '2026-01-01', hijri: null, calendar_source: 'GREGORIAN' },
      expiry_date: { gregorian: '2031-01-01', hijri: '1452-08-01', calendar_source: 'HIJRI' },
      issue_place: null,
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    });
    expect(values.calendar).toBe('HIJRI');
    expect(values.expiry_date).toBe('1452-08-01');
    expect(values.issue_date).toMatch(/^1447-/);
  });
});

describe('org unit and position forms', () => {
  it('never offers the unit itself or a unit below it as its parent', () => {
    const operations = MOCK_ORG_UNITS[3]!; // Operations → Riyadh, Jeddah
    const ids = allowedParents(MOCK_ORG_UNITS, operations.id).map((u) => u.name_en);
    expect(ids).toEqual(['Head Office', 'Human Resources', 'Finance']);
    expect(allowedParents(MOCK_ORG_UNITS, null)).toHaveLength(MOCK_ORG_UNITS.length);
  });

  it('validates names, code and SSCO; maps server errors', () => {
    expect(validateOrgUnit({ name_ar: '', name_en: 'x'.repeat(201), code: 'a b', parent_id: '' })).toEqual({
      name_ar: 'people:form.error.required',
      name_en: 'people:form.error.too_long',
      code: 'people:form.error.code',
    });
    expect(toOrgUnitInput({ name_ar: ' المبيعات ', name_en: 'Sales', code: '', parent_id: '' })).toEqual({
      name_ar: 'المبيعات',
      name_en: 'Sales',
      code: null,
      parent_id: null,
    });
    expect(validatePosition({ title_ar: 'محاسب', title_en: 'Accountant', ssco_code: '123' }).ssco_code).toBe('people:orgForm.error.ssco');
    expect(toPositionInput({ title_ar: 'محاسب', title_en: 'Accountant', ssco_code: '٢٤١١٠١' }).ssco_code).toBe('241101');
    expect(orgServerErrors([{ field: 'parent_id', code: 'CYCLE' }, { field: 'x', code: 'DUPLICATE' }], ['parent_id'] as const)).toEqual({
      parent_id: 'people:orgForm.error.cycle',
    });
  });
});

describe('nationalities', () => {
  it('names every ISO country in Arabic and English and sorts by the shown name', () => {
    expect(nationalityName('SAU', 'ar')).toBe('السعودية');
    expect(nationalityName('EGY', 'en')).toBe('Egypt');
    expect(nationalityName('XXX', 'en')).toBe('XXX');
    const ar = sortedNationalities('ar');
    expect(ar.length).toBeGreaterThan(240);
    const collator = new Intl.Collator('ar');
    for (let i = 1; i < ar.length; i += 1) {
      expect(collator.compare(nationalityName(ar[i - 1]!, 'ar'), nationalityName(ar[i]!, 'ar'))).toBeLessThanOrEqual(0);
    }
  });

  it('matches codes, country names and demonyms from files', () => {
    expect(matchNationality('sau')).toBe('SAU');
    expect(matchNationality('SA')).toBe('SAU');
    expect(matchNationality('سعودي')).toBe('SAU');
    expect(matchNationality('سعودية')).toBe('SAU');
    expect(matchNationality('Egyptian')).toBe('EGY');
    expect(matchNationality('مصر')).toBe('EGY');
    expect(matchNationality('India')).toBe('IND');
    expect(matchNationality('أردني')).toBe('JOR');
    expect(matchNationality('Atlantis')).toBeNull();
    expect(matchNationality('')).toBeNull();
  });
});
