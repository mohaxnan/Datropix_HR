import { describe, expect, it } from 'vitest';
import type { StructureAssignRow, StructureOverview } from './structureApi';
import { assignServerErrors, chosenRefusal, companyNumbers, keepChosen, managerGapLeft, readGap, refusalKey, shownGaps, validateAssign, waitingIds } from './structureModel';

const overview = (over: Partial<StructureOverview> = {}): StructureOverview => ({
  employees: 10,
  limited: false,
  without_manager: 1,
  without_org_unit: 0,
  without_work_location: 0,
  org_units: 4,
  positions: 3,
  work_locations: 2,
  org_units_without_head: 1,
  ...over,
});

const row = (employee_id: string, over: Partial<StructureAssignRow> = {}): StructureAssignRow => ({
  employee_id,
  outcome: 'DONE',
  change_id: 'c',
  change_status: 'APPLIED',
  error_code: null,
  error_field: null,
  ...over,
});

describe('structure model', () => {
  it('leaves the top of the company out of the without-manager gap (u677-2)', () => {
    expect(managerGapLeft(overview({ without_manager: 3, without_manager_top: 1 }))).toBe(2);
    expect(managerGapLeft(overview({ without_manager: 1, without_manager_top: 1 }))).toBe(0);
    // An older server sends no top count: everybody is still to fix.
    expect(managerGapLeft(overview({ without_manager: 2 }))).toBe(2);
  });

  it('reads only a known gap from the address', () => {
    expect(readGap('?gap=WITHOUT_ORG_UNIT')).toBe('WITHOUT_ORG_UNIT');
    expect(readGap('?gap=NOPE')).toBeNull();
    expect(readGap('')).toBeNull();
  });

  it('shows the work-location gap only while the company has an open place', () => {
    expect(shownGaps(overview())).toContain('WITHOUT_WORK_LOCATION');
    expect(shownGaps(overview({ work_locations: 0 }))).not.toContain('WITHOUT_WORK_LOCATION');
    // A narrow reader does not see the count of places: a gap above 0 says there are some.
    expect(shownGaps(overview({ limited: true, work_locations: null, without_work_location: 0 }))).not.toContain('WITHOUT_WORK_LOCATION');
    expect(shownGaps(overview({ limited: true, work_locations: null, without_work_location: 3 }))).toContain('WITHOUT_WORK_LOCATION');
  });

  it('gives no company-wide number to a narrow reader', () => {
    expect(companyNumbers(overview()).map((entry) => entry.key)).toEqual(['org_units', 'positions', 'work_locations']);
    expect(companyNumbers(overview({ limited: true, org_units: null, positions: null, work_locations: null }))).toEqual([]);
  });

  it('checks the value, the day and the reason', () => {
    const today = '2026-12-25';
    expect(validateAssign({ value: '', effective_date: today, reason: '' }, today)).toEqual({
      value: 'people:structure.assign.error.value',
      reason: 'people:form.error.required',
    });
    expect(validateAssign({ value: 'x', effective_date: '2028-01-01', reason: 'ab' }, today)).toEqual({
      effective_date: 'people:job.error.TOO_FAR_AHEAD',
      reason: 'people:job.error.shortReason',
    });
    expect(validateAssign({ value: 'x', effective_date: today, reason: 'Fine' }, today)).toEqual({});
  });

  it('puts a whole-request refusal on its field, or above the form for the chosen people', () => {
    expect(assignServerErrors([{ field: 'value', code: 'INVALID_REFERENCE' }])).toEqual({ value: 'people:structure.assign.error.INVALID_REFERENCE' });
    expect(chosenRefusal([{ field: 'employee_ids', code: 'TOO_MANY' }])).toBe('people:structure.assign.error.employees.TOO_MANY');
    expect(chosenRefusal([{ field: 'reason', code: 'INVALID_VALUE' }])).toBeNull();
  });

  it('says a manager who would manage himself apart from a loop, and any unknown code plainly', () => {
    const refused = (id: string, code: string) => row(id, { outcome: 'REFUSED', error_code: code, change_id: null, change_status: null });
    expect(refusalKey(refused('a', 'MANAGER_CYCLE'), { field: 'MANAGER', value: 'a' })).toBe('structure.refusal.SELF');
    expect(refusalKey(refused('a', 'MANAGER_CYCLE'), { field: 'MANAGER', value: 'b' })).toBe('structure.refusal.MANAGER_CYCLE');
    expect(refusalKey(refused('a', 'OWN_RECORD'), { field: 'ORG_UNIT', value: 'u' })).toBe('structure.refusal.OWN_RECORD');
    expect(refusalKey(refused('a', 'SOMETHING_NEW'), { field: 'ORG_UNIT', value: 'u' })).toBe('structure.refusal.other');
    expect(refusalKey(refused('a', 'VALUE_INACTIVE'), { field: 'GRADE', value: 'g' })).toBe('structure.refusal.VALUE_INACTIVE');
  });

  it('keeps the refused chosen and finds the changes that wait', () => {
    const rows = [row('a'), row('b', { outcome: 'REFUSED', change_id: null, change_status: null, error_code: 'NO_CHANGE' }), row('c', { change_status: 'SCHEDULED' })];
    expect([...keepChosen(new Set(['a', 'b', 'c', 'd']), rows)]).toEqual(['b']);
    expect(waitingIds(rows)).toEqual(['c']);
  });
});
