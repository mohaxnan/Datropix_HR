import { describe, expect, it } from 'vitest';
import type { EmploymentChange } from '../job/jobApi';
import type { Grade } from './cataloguesApi';
import {
  catalogueServerErrors,
  gradeValues,
  isGradeOrder,
  isInUse,
  nextGradeOrder,
  offeredValues,
  toGradeInput,
  toUnitInput,
  unitValues,
  validateGrade,
  validateUnit,
  waitingNaming,
} from './cataloguesModel';

const grade = (id: string, sort_order: number, active = true): Grade => ({
  id,
  code: null,
  name_ar: `درجة ${id}`,
  name_en: `Grade ${id}`,
  sort_order,
  active,
  active_employee_count: 0,
  created_at: '2026-01-01T09:00:00Z',
  updated_at: '2026-01-01T09:00:00Z',
});

describe('values offered for a new choice', () => {
  it('offers the switched-on values, and keeps his own switched-off one', () => {
    const list = [grade('a', 1), grade('b', 2, false), grade('c', 3)];
    expect(offeredValues(list).map((one) => one.id)).toEqual(['a', 'c']);
    expect(offeredValues(list, 'b').map((one) => one.id)).toEqual(['a', 'b', 'c']);
    expect(offeredValues(list, null).map((one) => one.id)).toEqual(['a', 'c']);
  });
});

describe('the grade form', () => {
  it('puts a new grade below the lowest one, never past 999', () => {
    expect(nextGradeOrder([])).toBe(1);
    expect(nextGradeOrder([grade('a', 4), grade('b', 2)])).toBe(5);
    expect(nextGradeOrder([grade('a', 999)])).toBe(999);
    expect(gradeValues(null, [grade('a', 7)]).sort_order).toBe('8');
    expect(gradeValues(grade('a', 7), []).sort_order).toBe('7');
  });

  it('takes a place from 1 to 999, Arabic digits too', () => {
    expect(isGradeOrder('1')).toBe(true);
    expect(isGradeOrder('٩٩٩')).toBe(true);
    for (const typed of ['', '0', '1000', '2.5', '-1', 'a']) expect(isGradeOrder(typed)).toBe(false);
    expect(validateGrade({ name_ar: '', name_en: 'x'.repeat(201), code: 'a b', sort_order: '0' })).toEqual({
      name_ar: 'people:form.error.required',
      name_en: 'people:form.error.too_long',
      code: 'people:form.error.code',
      sort_order: 'people:catalogue.error.order',
    });
  });

  it('sends the whole grade with its switch, the code in Latin digits or null', () => {
    expect(toGradeInput({ name_ar: ' الأولى ', name_en: 'First', code: 'G١', sort_order: '٣' }, true)).toEqual({
      name_ar: 'الأولى',
      name_en: 'First',
      code: 'G1',
      sort_order: 3,
      active: true,
    });
    expect(toGradeInput({ ...gradeValues(grade('a', 2), []), code: '' }, false)).toMatchObject({ code: null, sort_order: 2, active: false });
  });
});

describe('the business unit form', () => {
  it('keeps the manager by id and sends none as null', () => {
    const values = unitValues({
      id: 'u',
      code: 'RET',
      name_ar: 'التجزئة',
      name_en: 'Retail',
      manager: { id: 'm', employee_code: 'E1', full_name_ar: 'م', full_name_en: 'M' },
      active: false,
      active_employee_count: 3,
      created_at: '2026-01-01T09:00:00Z',
      updated_at: '2026-01-01T09:00:00Z',
    });
    expect(values).toEqual({ name_ar: 'التجزئة', name_en: 'Retail', code: 'RET', manager_employee_id: 'm' });
    expect(toUnitInput(values, false)).toEqual({ name_ar: 'التجزئة', name_en: 'Retail', code: 'RET', manager_employee_id: 'm', active: false });
    expect(toUnitInput({ ...values, manager_employee_id: '', code: ' ' }, true)).toMatchObject({ manager_employee_id: null, code: null, active: true });
    expect(validateUnit(unitValues(null))).toEqual({ name_ar: 'people:form.error.required', name_en: 'people:form.error.required' });
  });
});

describe('what the server refused', () => {
  it('says each refusal on its field', () => {
    expect(
      catalogueServerErrors([
        { field: 'code', code: 'DUPLICATE' },
        { field: 'manager_employee_id', code: 'INACTIVE' },
        { field: 'sort_order', code: 'INVALID_VALUE' },
        { field: 'name_en', code: 'TOO_LONG' },
      ]),
    ).toEqual({
      code: 'people:catalogue.error.codeTaken',
      manager_employee_id: 'people:catalogue.error.managerInactive',
      sort_order: 'people:catalogue.error.order',
      name_en: 'people:form.error.too_long',
    });
    expect(isInUse([{ field: 'id', code: 'IN_USE' }])).toBe(true);
    expect(isInUse([{ field: 'code', code: 'DUPLICATE' }])).toBe(false);
  });
});

describe('waiting changes that name a value (q689-6)', () => {
  const change = (status: EmploymentChange['status'], field: EmploymentChange['changes'][number]['field'], after: string | null): EmploymentChange => ({
    id: `${status}-${field}-${after}`,
    applied_at: null,
    cancelled_at: null,
    created_at: '2026-01-01T09:00:00Z',
    effective_date: '2027-01-01',
    employee: { id: 'e', employee_code: 'E1', full_name_ar: 'م', full_name_en: 'M' },
    failure_code: null,
    reason: 'test',
    requested_by: null,
    status,
    changes: [{ field, before: null, before_name: null, after, after_name: null }],
  });

  it('counts only the waiting ones that give this value in this field', () => {
    const changes = [
      change('SCHEDULED', 'GRADE', 'g1'),
      change('SCHEDULED', 'GRADE', 'g1'),
      change('SCHEDULED', 'GRADE', 'g2'),
      change('SCHEDULED', 'BUSINESS_UNIT', 'g1'),
      change('APPLIED', 'GRADE', 'g1'),
    ];
    expect(waitingNaming(changes, 'GRADE', 'g1')).toBe(2);
    expect(waitingNaming(changes, 'BUSINESS_UNIT', 'g1')).toBe(1);
    expect(waitingNaming(changes, 'GRADE', 'g3')).toBe(0);
  });
});
