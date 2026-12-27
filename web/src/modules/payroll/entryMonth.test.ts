import { describe, expect, it } from 'vitest';
import { entryRefusalOf, findSameEntry, planEntryMonth } from './entryMonth';
import { type HandoverRow, handoverBody, handoverRefusal, handoverTotals, searchRows } from './handoverModel';
import { PAYROLL_PATHS, readHandoverPath } from './paths';
import type { PayrollRun, RunEntry, RunStatus } from './payrollTypes';

const NOW = '2026-12';
const run = (month: string, status: RunStatus) => ({ id: `run-${month}`, month, status }) as PayrollRun;

describe('which month an entry enters (spec 14 §2.2)', () => {
  it('M1: one open run is the month, whatever its date', () => {
    const open = run('2026-11', 'CALCULATED');
    expect(planEntryMonth([run('2026-10', 'LOCKED'), open], NOW)).toEqual({ kind: 'open', runs: [open], preselected: open });
  });

  it('M2: several open runs: this month first, else the oldest open one', () => {
    const [oct, nov, dec] = [run('2026-10', 'DRAFT'), run('2026-11', 'CALCULATED'), run('2026-12', 'DRAFT')];
    expect(planEntryMonth([dec, nov, oct], NOW)).toMatchObject({ kind: 'open', runs: [oct, nov, dec], preselected: dec });
    expect(planEntryMonth([nov, oct], NOW)).toMatchObject({ preselected: oct });
    // This month has a run, but it is not open.
    expect(planEntryMonth([run('2026-12', 'LOCKED'), nov, oct], NOW)).toMatchObject({ preselected: oct });
  });

  it('a trial run (T-0244 S9) is never offered, also when it is this month, but it holds its month', () => {
    const nov = run('2026-11', 'CALCULATED');
    const trial = { ...run('2026-12', 'CALCULATED'), is_trial: true } as PayrollRun;
    expect(planEntryMonth([trial, nov], NOW)).toEqual({ kind: 'open', runs: [nov], preselected: nov });
    // Only a trial run open: the month after it is the one to create.
    expect(planEntryMonth([trial, run('2026-11', 'LOCKED')], NOW)).toEqual({ kind: 'create', month: '2027-01', newest: trial });
  });

  it('M3: nothing open and no run this month (or no run at all): create THIS month', () => {
    expect(planEntryMonth([], NOW)).toEqual({ kind: 'create', month: NOW, newest: null });
    expect(planEntryMonth([run('2026-11', 'REVIEWED')], NOW)).toEqual({ kind: 'create', month: NOW, newest: null });
    expect(planEntryMonth([run('2026-10', 'LOCKED')], NOW)).toEqual({ kind: 'create', month: NOW, newest: null });
  });

  it.each([
    ['M4', 'REVIEWED'],
    ['M5', 'APPROVED'],
    ['M6', 'LOCKED'],
  ] as const)('%s: newest run %s: says which run, offers the month after it (over the year end)', (_, status) => {
    const newest = run('2026-12', status);
    expect(planEntryMonth([run('2026-11', 'LOCKED'), newest], NOW)).toEqual({ kind: 'create', month: '2027-01', newest });
  });

  it('M7 and M8: reads the two refusals, and nothing else', () => {
    expect(entryRefusalOf([{ field: 'status', code: 'RUN_NOT_OPEN' }])).toBe('closed');
    expect(entryRefusalOf([{ field: 'employee_id', code: 'NOT_IN_RUN' }])).toBe('notInRun');
    expect(entryRefusalOf([{ field: 'amount', code: 'OUT_OF_RANGE' }])).toBeNull();
  });

  it('finds the same item: employee, kind, type and amount (hours for overtime)', () => {
    const entry = { employee_id: 'e1', kind: 'DEDUCTION', code: 'TRAFFIC_FINE', amount: 15_000, overtime_minutes: null } as RunEntry;
    const overtime = { employee_id: 'e1', kind: 'OVERTIME', code: 'OVERTIME', amount: null, overtime_minutes: 120 } as RunEntry;
    const body = { employee_id: 'e1', kind: 'DEDUCTION', code: 'TRAFFIC_FINE', amount: 15_000 } as const;
    expect(findSameEntry([entry], body, (item) => item.code)).not.toBeNull();
    expect(findSameEntry([entry], { ...body, amount: 15_001 }, (item) => item.code)).toBeNull();
    expect(findSameEntry([entry], { ...body, employee_id: 'e2' }, (item) => item.code)).toBeNull();
    expect(findSameEntry([entry], { ...body, code: 'PHONE_BILL' }, (item) => item.code)).toBeNull();
    expect(findSameEntry([overtime], { employee_id: 'e1', kind: 'OVERTIME', code: null, overtime_minutes: 120 }, (item) => item.code)).not.toBeNull();
    expect(findSameEntry([overtime], { employee_id: 'e1', kind: 'OVERTIME', code: null, overtime_minutes: 60 }, (item) => item.code)).toBeNull();
  });
});

describe('handover sheet', () => {
  const row = (code: string, net: number): HandoverRow => ({
    employee: {
      id: code,
      employee_code: code,
      full_name_ar: `موظف ${code}`,
      full_name_en: `Person ${code}`,
      org_unit_id: null,
      org_unit_name_ar: null,
      org_unit_name_en: null,
    },
    gross: 100_000,
    deductions: 100_000 - net,
    gosi_employee: 0,
    gosi_employer: 0,
    net,
  });

  it('hands over only amounts above zero, and still lists the rest', () => {
    expect(handoverTotals([row('E1', 80_000), row('E2', 0), row('E3', -5_000)])).toEqual({
      count: 3,
      gross: 300_000,
      deductions: 225_000,
      net: 75_000,
      due: 80_000,
      withoutAmount: 2,
    });
  });

  it('finds a person by either name or the number', () => {
    const rows = [row('E1', 1), row('E2', 1)];
    expect(searchRows(rows, 'person e2')).toEqual([rows[1]]);
    expect(searchRows(rows, 'موظف')).toHaveLength(2);
    expect(searchRows(rows, ' e1 ')).toEqual([rows[0]]);
  });

  it('asks for a department OR people, never both; layout and language only for the PDF', () => {
    const base = { runId: 'r', unit: 'u', chosen: ['E1'] };
    expect(handoverBody({ ...base, choice: 'all', pdf: null })).toEqual({ run_id: 'r' });
    expect(handoverBody({ ...base, choice: 'dept', pdf: null })).toEqual({ run_id: 'r', org_unit_id: 'u' });
    expect(handoverBody({ ...base, choice: 'some', pdf: { language: 'EN', perEmployee: true } })).toEqual({
      run_id: 'r',
      employee_ids: ['E1'],
      language: 'EN',
      layout: 'PER_EMPLOYEE',
    });
  });

  it('names the refusals it knows', () => {
    expect(handoverRefusal([{ field: 'org_unit_id', code: 'TOO_MANY_ROWS' }])).toBe('hs.tooMany');
    expect(handoverRefusal([{ field: 'employee_ids', code: 'NOT_IN_RUN' }])).toBe('hs.notInRun');
    expect(handoverRefusal([])).toBeNull();
  });

  it('reads its own path only', () => {
    const id = '90000000-0000-4000-8000-000000000001';
    expect(readHandoverPath(PAYROLL_PATHS.handover(id))).toBe(id);
    expect(readHandoverPath(PAYROLL_PATHS.run(id))).toBeNull();
    expect(PAYROLL_PATHS.handover(id, 'u1')).toBe(`/payroll/runs/${id}/handover?unit=u1`);
  });
});
