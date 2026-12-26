import { describe, expect, it } from 'vitest';
import type { WorkLocationValues } from '../job/jobForm';
import { areaServerErrors, areaValues, locationTimeZones, toAreaInput, validateArea, workLocationRefusals } from './areasModel';
import type { Area } from './cataloguesApi';

const AREA: Area = {
  id: 'a1',
  code: 'WST',
  name_ar: 'المنطقة الغربية',
  name_en: 'Western region',
  country: 'SAU',
  manager: { id: 'e1', employee_code: 'E1001', full_name_ar: 'م', full_name_en: 'M' },
  active: false,
  work_location_count: 2,
  active_employee_count: 5,
  created_at: '2026-01-01T09:00:00Z',
  updated_at: '2026-01-01T09:00:00Z',
};

describe('the area form (T-0249 S2)', () => {
  it('starts a new area in Saudi Arabia and an existing one from what it has', () => {
    expect(areaValues(null)).toEqual({ name_ar: '', name_en: '', code: '', country: 'SAU', manager_employee_id: '' });
    expect(areaValues(AREA)).toEqual({ name_ar: 'المنطقة الغربية', name_en: 'Western region', code: 'WST', country: 'SAU', manager_employee_id: 'e1' });
  });

  it('needs both names and a known alpha-3 country', () => {
    const values = { ...areaValues(null), name_ar: 'المنطقة', name_en: 'Region' };
    expect(validateArea(values)).toEqual({});
    expect(validateArea({ ...values, name_en: ' ', country: '' })).toEqual({ name_en: 'people:form.error.required', country: 'people:form.error.required' });
    expect(validateArea({ ...values, country: 'XYZ' })).toEqual({ country: 'people:area.error.country' });
    // Alpha-2 is not what the server stores.
    expect(validateArea({ ...values, country: 'SA' })).toEqual({ country: 'people:area.error.country' });
  });

  it('sends the whole area with its switch as it is; Arabic digits in the code in Latin', () => {
    const values = { ...areaValues(AREA), name_en: ' Western ', code: 'W٢', manager_employee_id: '' };
    expect(toAreaInput(values, AREA.active)).toEqual({
      name_ar: 'المنطقة الغربية',
      name_en: 'Western',
      code: 'W2',
      country: 'SAU',
      manager_employee_id: null,
      active: false,
    });
  });

  it('puts the server refusals on their fields', () => {
    expect(areaServerErrors([{ field: 'country', code: 'INVALID_VALUE' }])).toEqual({ country: 'people:area.error.country' });
    expect(areaServerErrors([{ field: 'code', code: 'DUPLICATE' }])).toEqual({ code: 'people:catalogue.error.codeTaken' });
    expect(areaServerErrors([{ field: 'manager_employee_id', code: 'INACTIVE' }])).toEqual({ manager_employee_id: 'people:catalogue.error.managerInactive' });
  });
});

describe('the area and time zone of a work location', () => {
  const values: WorkLocationValues = { name_ar: 'فرع', name_en: 'Branch', city: '', code: '', area_id: 'a1', time_zone: 'Asia/Dubai' };

  it('says why the area or the zone was refused', () => {
    expect(workLocationRefusals([{ field: 'area_id', code: 'INACTIVE' }], values)).toEqual({ area_id: 'people:area.error.inactive' });
    expect(workLocationRefusals([{ field: 'area_id', code: 'INVALID_REFERENCE' }], values)).toEqual({ area_id: 'people:area.error.gone' });
    expect(workLocationRefusals([{ field: 'time_zone', code: 'INVALID_FORMAT' }], values)).toEqual({ time_zone: 'people:area.error.timeZone' });
    expect(workLocationRefusals([{ field: 'code', code: 'DUPLICATE' }], values)).toEqual({ code: 'people:workLocation.codeTaken' });
  });

  it('lists the common zones first and keeps a stored zone the browser does not know', () => {
    const zones = locationTimeZones('');
    expect(zones.slice(0, 2)).toEqual(['Asia/Riyadh', 'Asia/Dubai']);
    expect(zones).not.toContain('');
    expect(new Set(zones).size).toBe(zones.length);
    expect(locationTimeZones('Mars/Olympus')).toContain('Mars/Olympus');
  });
});
