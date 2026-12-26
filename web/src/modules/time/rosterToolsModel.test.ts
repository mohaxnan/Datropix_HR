import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import {
  LEGAL_EXCEPTION_REASON_MAX,
  dayCountsByDate,
  exceptionReasonProblem,
  exceptionRefusal,
  mayPublish,
  publishInput,
  refusedConflicts,
  rosterSections,
  splitConflicts,
} from './rosterToolsModel';
import type { RosterConflict, RosterPublishPreview, RosterRow } from './scheduleTypes';

const U1 = '0a000000-0000-4000-8000-000000000001';
const U2 = '0a000000-0000-4000-8000-000000000002';
const L1 = '0b000000-0000-4000-8000-000000000001';
const E1 = 'aaaaaaaa-0000-4000-8000-000000000001';
const E2 = 'aaaaaaaa-0000-4000-8000-000000000002';

const row = (code: string, unit: string | null, place: string | null = null): RosterRow => ({
  employee_id: `e-${code}`,
  employee_code: code,
  full_name_ar: code,
  full_name_en: code,
  org_unit_id: unit,
  work_location_id: place,
  days: [],
});

const failure = (code: string, details: Array<{ field: string; code: string }> = []): ApiFailure => ({ kind: 'error', code, requestId: null, details });

const conflict = (overrides: Partial<RosterConflict>): RosterConflict => ({
  employee_id: E1,
  date: '2026-12-27',
  code: 'SHORT_DAILY_REST',
  blocking: false,
  law_article: null,
  minutes: 600,
  limit_minutes: 720,
  ...overrides,
});

const preview = (overrides: Partial<RosterPublishPreview> = {}): RosterPublishPreview => ({
  changes: [{} as RosterPublishPreview['changes'][number]],
  employees: 1,
  warnings: [],
  conflicts: [],
  blocked: false,
  ...overrides,
});

const SCOPE = { from: '2026-12-27', to: '2027-01-02', legal_entity_id: null, org_unit_id: null, shift_id: null };

describe('roster groups and counters', () => {
  it('cuts the loaded rows into their groups, sized by the server over every page', () => {
    const rows = [row('E1', U1), row('E2', U1), row('E3', U2), row('E4', null)];
    const sections = rosterSections(rows, [{ id: U1, employees: 5 }, { id: U2, employees: 1 }, { id: null, employees: 2 }], 'ORG_UNIT');
    expect(sections.map((section) => [section.id, section.employees, section.rows.map((one) => one.employee_code)])).toEqual([
      [U1, 5, ['E1', 'E2']],
      [U2, 1, ['E3']],
      [null, 2, ['E4']],
    ]);
  });

  it('groups by work location, counts unlisted groups by their rows, and keeps one section without grouping', () => {
    const rows = [row('E1', U1, L1), row('E2', U2, null)];
    expect(rosterSections(rows, [], 'WORK_LOCATION').map((section) => [section.id, section.employees])).toEqual([
      [L1, 1],
      [null, 1],
    ]);
    const flat = rosterSections(rows, [{ id: U1, employees: 9 }], '');
    expect(flat).toHaveLength(1);
    expect(flat[0]!.rows).toHaveLength(2);
  });

  it('finds the counters of a date', () => {
    const counts = dayCountsByDate([{ date: '2026-12-27', planned: 4, off: 1, on_leave: 1, unassigned: 0 }]);
    expect(counts.get('2026-12-27')?.planned).toBe(4);
    expect(counts.get('2026-12-28')).toBeUndefined();
  });
});

describe('conflicts across days', () => {
  it('puts the legal (blocking) ones apart from the warnings, each by date then person', () => {
    const weekly = conflict({ code: 'WEEKLY_HOURS_OVER_LEGAL', blocking: true, law_article: 98, minutes: 3240, limit_minutes: 2880 });
    const late = conflict({ employee_id: E2, date: '2026-12-29' });
    const early = conflict({ employee_id: E2, date: '2026-12-28', code: 'SHIFT_ON_LEAVE', minutes: null, limit_minutes: null });
    const { blocking, warnings } = splitConflicts([late, weekly, early]);
    expect(blocking).toEqual([weekly]);
    expect(warnings).toEqual([early, late]);
  });

  it('reads the legal conflicts of a refused publish, and nothing from other refusals', () => {
    const refused = failure('CONFLICT', [
      { field: E1, code: 'WEEKLY_HOURS_OVER_LEGAL_20261227' },
      { field: 'from', code: 'SHEET_CONFIRMED' },
    ]);
    expect(refusedConflicts(refused)).toEqual([{ employeeId: E1, code: 'WEEKLY_HOURS_OVER_LEGAL', date: '2026-12-27' }]);
    expect(refusedConflicts(failure('CONFLICT', [{ field: E1, code: 'OVERLAP_20261227_20261228' }]))).toEqual([]);
    expect(refusedConflicts(failure('VALIDATION_FAILED', [{ field: E1, code: 'WEEKLY_HOURS_OVER_LEGAL_20261227' }]))).toEqual([]);
  });
});

describe('the approved exception', () => {
  it('needs a reason of 1–300 characters, counted as characters', () => {
    expect(exceptionReasonProblem('   ')).toBe('REQUIRED');
    expect(exceptionReasonProblem(' موافقة رقم 12 ')).toBeNull();
    expect(exceptionReasonProblem('ع'.repeat(LEGAL_EXCEPTION_REASON_MAX))).toBeNull();
    expect(exceptionReasonProblem('ع'.repeat(LEGAL_EXCEPTION_REASON_MAX + 1))).toBe('TOO_LONG');
    expect(exceptionRefusal(failure('VALIDATION_FAILED', [{ field: 'legal_exception_reason', code: 'TOO_LONG' }]))).toBe('TOO_LONG');
    expect(exceptionRefusal(failure('VALIDATION_FAILED', [{ field: 'from', code: 'REQUIRED' }]))).toBeNull();
  });

  it('lets a blocked roster publish only with the switch on and a reason; warnings never stop it', () => {
    const off = { notify: true, accept: false, reason: '' };
    expect(mayPublish(null, off)).toBe(false);
    expect(mayPublish(preview({ changes: [] }), off)).toBe(false);
    expect(mayPublish(preview({ conflicts: [conflict({})] }), off)).toBe(true);
    const blocked = preview({ blocked: true, conflicts: [conflict({ code: 'WEEKLY_HOURS_OVER_LEGAL', blocking: true, law_article: 98 })] });
    expect(mayPublish(blocked, off)).toBe(false);
    expect(mayPublish(blocked, { ...off, accept: true })).toBe(false);
    expect(mayPublish(blocked, { ...off, reason: 'موافقة' })).toBe(false);
    expect(mayPublish(blocked, { ...off, accept: true, reason: 'موافقة' })).toBe(true);
  });

  it('sends the exception only while the preview is blocked and the switch is on', () => {
    const blocked = preview({ blocked: true });
    expect(publishInput(SCOPE, blocked, { notify: false, accept: true, reason: '  موافقة 7  ' })).toEqual({
      ...SCOPE,
      notify: false,
      accept_legal_conflicts: true,
      legal_exception_reason: 'موافقة 7',
    });
    expect(publishInput(SCOPE, blocked, { notify: true, accept: false, reason: 'نص' })).toEqual({ ...SCOPE, notify: true });
    expect(publishInput(SCOPE, preview(), { notify: true, accept: true, reason: 'نص' })).toEqual({ ...SCOPE, notify: true });
  });
});
