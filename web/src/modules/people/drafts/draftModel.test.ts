import { describe, expect, it } from 'vitest';
import { TYPED_HUNDREDTHS } from '@/test/typedNumbers';
import {
  type DraftValues,
  bringTogether,
  daysLeft,
  draftProblems,
  draftServerErrors,
  emptyDraft,
  isDirty,
  knownStep,
  problemsOf,
  stepOf,
  switchContract,
  takeSaved,
  toDraftData,
  unsavable,
  valuesFromDraft,
} from './draftModel';

const person = (change: Partial<DraftValues> = {}): DraftValues => ({ ...emptyDraft(), ...change });
const withContract = (change: Partial<DraftValues> = {}) =>
  ({ ...switchContract(person({ hire_date: '2026-02-01' }), true), 'contract.basic_salary': '8000', ...change }) as DraftValues;

describe('what is kept of an unfinished person', () => {
  it('sends empty fields as empty, never as a text', () => {
    const data = toDraftData(person({ first_name_ar: ' سعد ' }), 'person');
    expect(data).toMatchObject({ step: 'person', first_name_ar: 'سعد', family_name_ar: null, gender: null, hire_date: null, legal_entity_id: null, contract: null });
    expect(Object.values(data)).not.toContain('');
  });

  it('gives everything back as it was typed, also the choice of the iqama without its number', () => {
    const typed = withContract({ id_type: 'IQAMA', 'contract.housing_allowance': '1250.50', 'contract.contract_type': 'FIXED' });
    const back = valuesFromDraft(toDraftData(typed, 'contract'));
    expect(back).toEqual(typed);
    expect(isDirty(typed, back)).toBe(false);
    expect(toDraftData(typed, 'contract').contract).toMatchObject({ basic_salary: 800000, housing_allowance: 125050, weekly_hours: 48, end_date: null });
  });

  // Every save replaces the draft: what the form cannot show must go back as it was read.
  it('keeps a birth date written in Hijri, and the second number of a person with both', () => {
    const stored = {
      ...toDraftData(person(), 'person'),
      birth_date: { gregorian: '1999-12-31', hijri: '1420-09-23', calendar_source: 'HIJRI' as const },
      national_id: '1000000009',
      iqama_number: '2000000001',
    };
    const typed = { ...valuesFromDraft(stored), first_name_ar: 'سعد' };
    expect(toDraftData(typed, 'person', stored)).toMatchObject({ birth_date: stored.birth_date, national_id: '1000000009', iqama_number: '2000000001' });
    expect(toDraftData({ ...typed, birth_date: '1999-12-30' }, 'person', stored).birth_date).toEqual({ gregorian: '1999-12-30', hijri: null, calendar_source: 'GREGORIAN' });
  });

  it.each(TYPED_HUNDREDTHS)('a salary typed as %s is kept right or stops the save', (typed, halalas) => {
    const values = withContract({ 'contract.basic_salary': typed });
    expect(unsavable(values)).toEqual(halalas === null ? { 'contract.basic_salary': 'people:contractForm.error.money' } : {});
    expect(toDraftData(values, 'contract').contract?.basic_salary).toBe(halalas);
  });

  it('stops only at what cannot be kept; a wrong identity number can wait', () => {
    expect(unsavable(person({ id_number: '12', iban: 'SA1' }))).toEqual({});
    expect(unsavable(withContract({ 'contract.basic_salary': 'eight' }))).toEqual({ 'contract.basic_salary': 'people:contractForm.error.money' });
    // Switched off, the contract does not count.
    expect(unsavable(withContract({ 'contract.basic_salary': 'eight', with_contract: '' }))).toEqual({});
    expect(isDirty(withContract({ 'contract.basic_salary': 'eight' }), withContract({ 'contract.basic_salary': '' }))).toBe(true);
  });

  it('switching the contract off and on again keeps what was typed', () => {
    const off = switchContract(withContract(), false);
    expect(switchContract(off, true)['contract.basic_salary']).toBe('8000');
  });
});

describe('what is left', () => {
  it('names every missing or wrong field at once, also of the contract, in the order of the steps', () => {
    const problems = draftProblems(withContract({ id_number: '12', 'contract.basic_salary': '' }), { today: '2026-12-17' });
    expect(problemsOf('check', problems)).toEqual([
      'first_name_ar',
      'family_name_ar',
      'first_name_en',
      'family_name_en',
      'gender',
      'employee_code',
      'legal_entity_id',
      'id_number',
      'contract.basic_salary',
    ]);
    expect(problemsOf('identity', problems)).toEqual(['id_number']);
    expect(stepOf('contract.basic_salary')).toBe('contract');
  });

  it('a birth date after the first day is wrong before the server says so', () => {
    const problems = draftProblems(person({ birth_date: '2026-03-01', hire_date: '2026-02-01' }), { today: '2026-12-17' });
    expect(problems.birth_date).toBe('people:form.error.birth_after_hire');
  });

  it('reads the fields of a refusal, those of the contract by their prefix', () => {
    expect(draftServerErrors([{ field: 'housing_allowance', code: 'ITEM_OFF' }])).toMatchObject({ 'contract.housing_allowance': 'people:contractForm.error.housingOff' });
    expect(
      draftServerErrors([
        { field: 'iqama_number', code: 'DUPLICATE' },
        { field: 'contract.end_date', code: 'REQUIRED' },
        { field: 'version', code: 'X' },
      ]),
    ).toEqual({ id_number: 'people:form.error.duplicate', 'contract.end_date': 'people:form.error.required' });
  });

  it('opens an unknown step at the beginning', () => {
    expect(knownStep('identity')).toBe('identity');
    expect(knownStep('later-version')).toBe('person');
    expect(knownStep(null)).toBe('person');
  });
});

describe('two people on the same draft', () => {
  const base = person({ first_name_ar: 'سعد', mobile: '0500000000' });

  it('joins changes in different fields and asks only about the same one', () => {
    const typed = { ...base, family_name_ar: 'المثالي', mobile: '0500000001' };
    const theirs = { ...base, employee_code: 'E9', mobile: '0500000002' };
    const { values, both } = bringTogether(base, typed, theirs);
    expect(values).toMatchObject({ family_name_ar: 'المثالي', employee_code: 'E9', mobile: '0500000001' });
    expect(both).toEqual(['mobile']);
    expect(takeSaved(values, theirs, 'mobile').mobile).toBe('0500000002');
  });

  it('keeps the kind of identity with its number', () => {
    const typed = { ...base, id_number: '1000000008' };
    const theirs = { ...base, id_type: 'IQAMA', id_number: '2000000006' };
    const { values, both } = bringTogether(base, typed, theirs);
    expect(values).toMatchObject({ id_type: 'NATIONAL_ID', id_number: '1000000008' });
    expect(both).toEqual(['id_number']);
    expect(takeSaved(values, theirs, 'id_number')).toMatchObject({ id_type: 'IQAMA', id_number: '2000000006' });
  });

  it('a contract the colleague took away does not take my typed pay with it', () => {
    const before = withContract();
    const typed = { ...before, 'contract.basic_salary': '9000' };
    const theirs = person({ hire_date: '2026-02-01' });
    const { values, both } = bringTogether(before, typed, theirs);
    expect(values).toMatchObject({ with_contract: 'yes', 'contract.basic_salary': '9000', 'contract.start_date': '2026-02-01' });
    expect(both).toEqual(['with_contract']);
    expect(bringTogether(before, before, theirs).values.with_contract).toBe('');
  });
});

it('counts the days until a draft is deleted', () => {
  const now = Date.parse('2026-12-17T09:00:00Z');
  expect(daysLeft('2027-01-16T08:59:00Z', now)).toBe(30);
  expect(daysLeft('2026-12-18T10:00:00Z', now)).toBe(2);
  expect(daysLeft('2026-12-18T08:00:00Z', now)).toBe(0);
});
