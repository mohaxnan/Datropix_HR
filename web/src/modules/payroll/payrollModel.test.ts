import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { payrollResources } from '@datropix/i18n/payroll';
import { describe, expect, it } from 'vitest';
import { nameKey } from './entryName';
import { readPayrollPath, readRunsQuery } from './paths';
import {
  EMPTY_ENTRY,
  ENTRY_TYPES,
  OTHER_ENTRY_CODE,
  actionsFor,
  carriedOf,
  carriedTotal,
  carryReasons,
  comparedItems,
  distinctLabels,
  entryServerErrors,
  formatHours,
  formatSar,
  isChanged,
  isKnownLineCode,
  itemAmounts,
  itemColumns,
  itemKey,
  notPricedInRun,
  notPricedOf,
  parseOvertime,
  parseSar,
  payslipColumns,
  readableCode,
  reasonError,
  sarInputValue,
  serverErrors,
  validateComponent,
  validateEntry,
  warningKey,
} from './payrollModel';
import type { ComparisonItem, PayLine } from './payrollTypes';

const RUN = '90000000-0000-4000-8000-000000000001';
const EMP = '0c000000-0000-4000-8000-000000000001';

describe('money', () => {
  it.each([
    [0, '0.00'],
    [5, '0.05'],
    [100, '1.00'],
    [123456, '1,234.56'],
    [100000000, '1,000,000.00'],
    [-1050, '-10.50'],
  ])('formats %i halalas as %s SAR', (halalas, text) => {
    expect(formatSar(halalas)).toBe(text);
  });

  it('signs a difference only when asked', () => {
    expect(formatSar(2500, { signed: true })).toBe('+25.00');
    expect(formatSar(-2500, { signed: true })).toBe('-25.00');
    expect(formatSar(0, { signed: true })).toBe('0.00');
  });

  it.each([
    ['250', 25000],
    ['1250.5', 125050],
    ['1,250.50', 125050],
    ['١٢٥٠٫٧٥', 125075],
    ['0.01', 1],
    ['1,250', 125000],
    ['12,500.50', 1250050],
    ['1,250,000', 125000000],
    ['١٢٫٥٠', 1250],
    ['١٬٢٥٠', 125000],
    ['١،٢٥٠٫٥', 125050],
    [' 1 250.50 ', 125050],
  ])('parses %s as %i halalas', (input, halalas) => {
    expect(parseSar(input)).toBe(halalas);
  });

  it.each(['', '0', '-5', '1.234', 'abc', '12.3.4', '100000000', '12,50', '12،50', '١٢٬٥٠', '1,2500', '1250,000', ',50', '0,250', '1,250,00', '1,250 000', '12 50', '1,250,'])('refuses %s', (input) => {
    expect(parseSar(input)).toBeNull();
  });

  it('never goes through floating point (0.29 SAR stays 29 halalas)', () => {
    expect(parseSar('0.29')).toBe(29);
    expect(parseSar('1.15')).toBe(115);
    expect(sarInputValue(115)).toBe('1.15');
  });
});

describe('overtime hours', () => {
  it.each([
    ['4', 240],
    ['2:30', 150],
    ['٢:١٥', 135],
  ])('%s → %i minutes', (input, minutes) => {
    expect(parseOvertime(input)).toBe(minutes);
  });

  it.each(['', '0', '2:75', '201', 'x'])('refuses %s', (input) => {
    expect(parseOvertime(input)).toBeNull();
  });

  it('formats minutes as H:MM', () => {
    expect(formatHours(150)).toBe('2:30');
    expect(formatHours(0)).toBe('0:00');
  });
});

describe('payslip columns', () => {
  const line = (code: string, kind: PayLine['kind'], amount: number): PayLine => ({ code, kind, amount, quantity: null, unit: null, rate_bp: null });
  it('groups lines into the run table columns (GOSI and employer share apart)', () => {
    const columns = payslipColumns({
      gross_amount: 1_160_000,
      net_amount: 1_041_250,
      lines: [
        line('BASIC', 'EARNING', 800_000),
        line('HOUSING', 'EARNING', 200_000),
        line('TRANSPORT', 'EARNING', 50_000),
        line('BONUS', 'EARNING', 10_000),
        line('OVERTIME', 'EARNING', 100_000),
        line('ABSENCE', 'DEDUCTION', 20_000),
        line('GOSI_EMPLOYEE', 'DEDUCTION', 97_500),
        line('GOSI_EMPLOYER', 'EMPLOYER', 117_500),
      ],
    });
    expect(columns).toEqual({
      basic: 800_000,
      allowances: 260_000,
      overtime: 100_000,
      deductions: 20_000,
      gosi: 97_500,
      employerGosi: 117_500,
      gross: 1_160_000,
      net: 1_041_250,
    });
  });
});

describe('run status → actions', () => {
  it('offers what each status allows', () => {
    expect(actionsFor('DRAFT')).toEqual(['calculate', 'entries']);
    expect(actionsFor('CALCULATED')).toEqual(['calculate', 'review', 'entries']);
    expect(actionsFor('REVIEWED')).toEqual([]);
    expect(actionsFor('APPROVED')).toEqual(['lock', 'handover']);
    expect(actionsFor('LOCKED')).toEqual(['payments', 'handover', 'wps']);
  });

  it('marks a row changed when new, changed or the net moved', () => {
    const base = { employee_id: EMP, employee_code: 'E1', previous_net: 1, current_net: 1, previous_gross: 1, current_gross: 1, changed_codes: [] };
    expect(isChanged(undefined)).toBe(false);
    expect(isChanged({ ...base, change: 'SAME', net_difference: 0 })).toBe(false);
    expect(isChanged({ ...base, change: 'NEW', net_difference: 0 })).toBe(true);
    expect(isChanged({ ...base, change: 'CHANGED', net_difference: 0 })).toBe(true);
    expect(isChanged({ ...base, change: 'SAME', net_difference: 5 })).toBe(true);
  });
});

describe('entry form', () => {
  it('asks for the employee, the type and the amount', () => {
    expect(validateEntry(EMPTY_ENTRY).errors).toEqual({ employee_id: 'form.required', name: 'form.required', amount: 'form.required' });
  });

  it('builds an addition in halalas with the chosen type', () => {
    const { body } = validateEntry({ ...EMPTY_ENTRY, employee_id: EMP, amount: '500.25', code: 'BONUS', note: ' Eid ' });
    expect(body).toEqual({ employee_id: EMP, kind: 'ADDITION', code: 'BONUS', amount: 50025, overtime_minutes: null, note: 'Eid' });
  });

  it('builds a deduction without a note (T-0167: the Owner could not save one)', () => {
    const { body, errors } = validateEntry({ ...EMPTY_ENTRY, employee_id: EMP, kind: 'DEDUCTION', amount: '150', code: 'TRAFFIC_FINE' });
    expect(errors).toEqual({});
    expect(body).toEqual({ employee_id: EMP, kind: 'DEDUCTION', code: 'TRAFFIC_FINE', amount: 15000, overtime_minutes: null, note: null });
  });

  it('sends a typed name as it is, with the English name only when there is one (T-0180)', () => {
    const typed = { ...EMPTY_ENTRY, employee_id: EMP, kind: 'DEDUCTION' as const, amount: '50', name: ' عجز الصندوق ' };
    expect(validateEntry(typed).body).toMatchObject({ code: null, name_ar: 'عجز الصندوق', name_en: null, amount: 5000 });
    expect(validateEntry({ ...typed, name_en: 'Till shortage' }).body).toMatchObject({ name_en: 'Till shortage' });
    // A picked name goes by its code alone: the server refuses a code together with a name.
    expect(validateEntry({ ...typed, code: 'NAME_1' }).body).not.toHaveProperty('name_ar');
  });

  it('refuses a name that is too long or has only symbols, in both languages', () => {
    const typed = { ...EMPTY_ENTRY, employee_id: EMP, amount: '50' };
    expect(validateEntry({ ...typed, name: '+ - !' }).errors).toEqual({ name: 'entries.error.nameSymbols' });
    expect(validateEntry({ ...typed, name: 'س'.repeat(61) }).errors).toEqual({ name: 'entries.error.nameLong' });
    expect(validateEntry({ ...typed, name: 'س'.repeat(60) }).errors).toEqual({});
    expect(validateEntry({ ...typed, name: 'بدل زي', name_en: '***' }).errors).toEqual({ name_en: 'entries.error.nameSymbols' });
  });

  it('puts every refusal about the name under the name', () => {
    const refused = (field: string, code: string) => entryServerErrors([{ field, code }]);
    expect(refused('name_ar', 'RESERVED_NAME')).toEqual({ name: 'entries.error.nameReserved' });
    expect(refused('name_ar', 'REQUIRED')).toEqual({ name: 'form.required' });
    expect(refused('name_ar', 'TOO_LONG')).toEqual({ name: 'entries.error.nameLong' });
    expect(refused('name_ar', 'INVALID_VALUE')).toEqual({ name: 'entries.error.nameSymbols' });
    expect(refused('code', 'RESERVED_CODE')).toEqual({ name: 'entries.error.nameReserved' });
    expect(refused('code', 'NOT_FOUND')).toEqual({ name: 'entries.error.nameGone' });
    expect(refused('name_en', 'RESERVED_NAME')).toEqual({ name_en: 'entries.error.nameReserved' });
    expect(refused('note', 'REQUIRED')).toEqual({ note: 'entries.error.otherNote' });
    expect(refused('overtime_minutes', 'OUT_OF_RANGE')).toEqual({ hours: 'entries.error.hours' });
  });

  it('"Other" needs the note that says what it is', () => {
    for (const [kind, code] of [['ADDITION', OTHER_ENTRY_CODE.ADDITION], ['DEDUCTION', OTHER_ENTRY_CODE.DEDUCTION]] as const) {
      expect(validateEntry({ ...EMPTY_ENTRY, employee_id: EMP, kind, amount: '10', code, note: '  ' }).errors).toEqual({ note: 'entries.error.otherNote' });
      expect(validateEntry({ ...EMPTY_ENTRY, employee_id: EMP, kind, amount: '10', code, note: 'Uniform' }).body).toMatchObject({ code, note: 'Uniform' });
    }
  });

  it('builds overtime from hours, without an amount or a type', () => {
    const { body, errors } = validateEntry({ ...EMPTY_ENTRY, employee_id: EMP, kind: 'OVERTIME', hours: '3:30', amount: 'ignored', code: 'BONUS' });
    expect(errors).toEqual({});
    expect(body).toMatchObject({ kind: 'OVERTIME', amount: null, overtime_minutes: 210, code: null });
  });

  it('refuses bad hours', () => {
    expect(validateEntry({ ...EMPTY_ENTRY, employee_id: EMP, kind: 'OVERTIME', hours: '9:99' }).errors).toEqual({ hours: 'entries.error.hours' });
  });
});

describe('line names (one shared list, T-0167)', () => {
  it('names every entry type, loans and penalties, and keeps the seed codes', () => {
    const all = [...ENTRY_TYPES.ADDITION, ...ENTRY_TYPES.DEDUCTION, 'LOAN_INSTALLMENT', 'DISCIPLINARY_DEDUCTION', 'SUSPENSION_UNPAID', 'SALARY_ADVANCE'];
    for (const code of all) expect(isKnownLineCode(code)).toBe(true);
    expect(ENTRY_TYPES.ADDITION).toContain('BONUS');
    expect(ENTRY_TYPES.DEDUCTION).toContain('ADVANCE_RECOVERY');
    expect(ENTRY_TYPES.ADDITION.at(-1)).toBe(OTHER_ENTRY_CODE.ADDITION);
    expect(ENTRY_TYPES.DEDUCTION.at(-1)).toBe(OTHER_ENTRY_CODE.DEDUCTION);
  });

  it('names the sick-pay line (T-0169)', () => {
    expect(isKnownLineCode('SICK_LEAVE_REDUCED')).toBe(true);
  });

  it('makes an unknown older code readable', () => {
    expect(isKnownLineCode('BONUS_Q4')).toBe(false);
    expect(readableCode('BONUS_Q4')).toBe('BONUS Q4');
  });
});

describe('names without spelling differences (as backend entry_names.rs)', () => {
  it('spelling variants have one key', () => {
    for (const [a, b] of [
      ['عجز الصندوق', '  عجز   الصندوق '],
      ['عجز الصندوق', 'عَجْزُ الصُّندوق'],
      ['عجز الصندوق', 'عجـــز الصندوق'],
      ['مكافأة الأداء', 'مكافاه الاداء'],
      ['مستوى', 'مستوي'],
      ['دفعة ١٢', 'دفعة 12'],
      ['دفعة ۱۲', 'دفعة 12'],
      ['Till shortage', 'TILL\u00a0Shortage\t'],
      ['Café', 'cafe'],
      ['عجز\u200F الصندوق\u200B', 'عجز الصندوق'],
    ] as const) {
      expect(nameKey(a)).toBe(nameKey(b));
    }
  });

  it('different names stay different', () => {
    for (const [a, b] of [['عجز الصندوق', 'عجز صندوق'], ['دفعة 1', 'دفعة 11'], ['Fine +', 'Fine -'], ['قلم', 'فلم']] as const) {
      expect(nameKey(a)).not.toBe(nameKey(b));
    }
  });
});

describe('the total columns opened into items (T-0180)', () => {
  const line = (code: string, kind: PayLine['kind'], amount: number, name_ar?: string): PayLine => ({ code, kind, amount, name_ar, quantity: null, unit: null, rate_bp: null });
  const slips = [
    { lines: [line('BASIC', 'EARNING', 1_000), line('HOUSING', 'EARNING', 200), line('NAME_B', 'DEDUCTION', 30, 'ب'), line('GOSI_EMPLOYEE', 'DEDUCTION', 90)] },
    {
      lines: [
        line('SICK_LEAVE_REDUCED', 'DEDUCTION', 5),
        line('SICK_LEAVE_REDUCED', 'DEDUCTION', 6),
        line('SAME', 'EARNING', 7),
        line('SAME', 'DEDUCTION', 8),
        line('NAME_A', 'DEDUCTION', 9, 'أ'),
        line('OVERTIME', 'EARNING', 10),
        line('GOSI_EMPLOYER', 'EMPLOYER', 11),
      ],
    },
  ];

  it('one column per code and kind, in the order of the run, without the columns that stand alone', () => {
    const order = [{ code: 'SICK_LEAVE_REDUCED', kind: 'DEDUCTION' as const }, { code: 'NAME_A', kind: 'DEDUCTION' as const }, { code: 'NAME_B', kind: 'DEDUCTION' as const }];
    const items = itemColumns(slips, order);
    expect(items.allowances.map((item) => item.code)).toEqual(['HOUSING', 'SAME']);
    // SAME is not in the order (the names could not be read): it comes last instead of being lost.
    expect(items.deductions.map((item) => item.code)).toEqual(['SICK_LEAVE_REDUCED', 'NAME_A', 'NAME_B', 'SAME']);
  });

  it('the items of an employee add up to his total columns', () => {
    for (const slip of slips) {
      const total = payslipColumns({ ...slip, gross_amount: 0, net_amount: 0 });
      const amounts = itemAmounts(slip);
      const items = itemColumns(slips, []);
      for (const group of ['allowances', 'deductions'] as const) {
        expect(items[group].reduce((sum, item) => sum + (amounts.get(itemKey(item)) ?? 0), 0)).toBe(total[group]);
      }
    }
  });

  it('two items with one name are told apart', () => {
    expect(distinctLabels(['عجز', 'زي', 'عجز'])).toEqual(['عجز', 'زي', 'عجز (2)']);
  });
});

describe('warning texts (T-0182)', () => {
  it('every code of Payslip.warnings in the contract has an Arabic and an English text', () => {
    const contract = readFileSync(resolve(__dirname, '../../../../contracts/openapi.yaml'), 'utf8').replaceAll('\r\n', '\n');
    const payslip = /\n {4}Payslip:\n([\s\S]*?)\n {4}\w+:\n/.exec(contract)![1]!;
    const description = /\n {8}warnings:\n([\s\S]*)/.exec(payslip)![1]!;
    const codes = [...new Set(description.match(/\b[A-Z]+(?:_[A-Z]+)+\b/g))];
    expect(codes).toEqual(expect.arrayContaining(['NO_ATTENDANCE_RECORDED', 'ATTENDANCE_PARTIAL', 'NET_NEGATIVE', 'NO_CONTRACT']));
    expect(codes.length).toBeGreaterThanOrEqual(8);
    for (const locale of ['ar', 'en'] as const) {
      const texts: Record<string, string> = payrollResources[locale].warning;
      expect(codes.filter((code) => !texts[code])).toEqual([]);
    }
  });

  it('a sent or locked run is not told to recalculate, to review before sending or to enter anything (T-0279 S2d F10)', () => {
    const toDo = { ar: /أعد (الاحتساب|الحساب)|قبل (الاعتماد|الإرسال)|لا يُرسل/, en: /calculate again|before (approval|you send)|cannot be sent/i };
    for (const locale of ['ar', 'en'] as const) {
      const all = payrollResources[locale] as unknown as Record<string, Record<string, string>>;
      for (const code of Object.keys(all.warning!)) {
        const [part, name] = warningKey(code, false).split('.') as [string, string];
        expect(all[part]![name], `${locale} ${code}`).toBeTruthy();
        expect(all[part]![name], `${locale} ${code}`).not.toMatch(toDo[locale]);
        expect(warningKey(code, true)).toBe(`warning.${code}`);
      }
    }
  });
});

describe('names of payslip lines (q398-3)', () => {
  it('are the same on the screen and on the printed payslip, and both offer the same types', () => {
    const source = readFileSync(resolve(__dirname, '../../../../backend/crates/payroll/src/payslip_pdf.rs'), 'utf8').replaceAll('\r\n', '\n');
    const printed = (list: string) =>
      [...new RegExp(`const ${list}: [^=]*= &\\[\\n([\\s\\S]*?)\\n\\];`).exec(source)![1]!.matchAll(/\(\s*"([A-Z_]+)",\s*"([^"]+)",\s*"([^"]+)",?\s*\)/g)].map(
        ([, code, ar, en]) => ({ code: code!, ar: ar!, en: en! }),
      );
    const entries = printed('ENTRY_LABELS');
    const system = printed('SYSTEM_LABELS');
    expect(system.length).toBeGreaterThanOrEqual(19);
    // The ready additions have their names where they are offered (T-0280 S3f).
    const names = readFileSync(resolve(__dirname, '../../../../backend/crates/payroll/src/entry_names.rs'), 'utf8');
    const ready = [...names.matchAll(/\bready\(\s*"([A-Z_]+)",\s*"([^"]+)",\s*"([^"]+)",?\s*\)/g)].map(([, code, ar, en]) => ({ code: code!, ar: ar!, en: en! }));
    // The two deductions come with the server of T-0280 S3l (#1035), which is merged by itself: until then only the page has them.
    const coming = ['DED_READY_PENALTY', 'DED_READY_ADJUSTMENT'].filter((code) => !ready.some((one) => one.code === code));
    expect(ready).toHaveLength(10 - coming.length);
    // The recovery of an advance is a line of the loans module too, so the server has it among its own.
    expect([...[...entries, ...ready].map(({ code }) => code), 'ADVANCE_RECOVERY', ...coming].sort()).toEqual([...ENTRY_TYPES.ADDITION, ...ENTRY_TYPES.DEDUCTION].sort());
    // A code that is not in the list shows raw, whatever the text files say (T-0203: CORRECTION_ADDED).
    expect(system.filter(({ code }) => !isKnownLineCode(code))).toEqual([]);
    const screen = { ar: payrollResources.ar.line as Record<string, string>, en: payrollResources.en.line as Record<string, string> };
    const all = [...entries, ...ready, ...system];
    expect(all.map(({ code }) => ({ code, ar: screen.ar[code], en: screen.en[code] }))).toEqual(all);
    // What a payslip from before keeps (T-0280 S3c).
    const old = { ar: payrollResources.ar.oldLine as Record<string, string>, en: payrollResources.en.oldLine as Record<string, string> };
    expect(Object.keys(old.ar).map((code) => ({ code, ar: old.ar[code], en: old.en[code] }))).toEqual(printed('OLD_NAMES'));
  });
});

describe('recurring component form', () => {
  const ok = { name_ar: 'بدل النقل', name_en: 'Transport', amount: '500', effective_from: '2026-12-01', effective_to: '' };
  it('builds the body', () => {
    expect(validateComponent(ok).body).toEqual({ name_ar: 'بدل النقل', name_en: 'Transport', amount: 50000, effective_from: '2026-12-01', effective_to: null });
  });
  it('refuses an end before the start', () => {
    expect(validateComponent({ ...ok, effective_to: '2026-11-30' }).errors).toEqual({ effective_to: 'pay.error.toBeforeFrom' });
  });
  it('sends no code, and needs no English name: the server has both rules (T-0226)', () => {
    expect(validateComponent({ ...ok, name_en: ' ' }).body).toMatchObject({ name_ar: 'بدل النقل', name_en: null });
    expect(validateComponent({ ...ok, name_ar: ' ' }).errors).toEqual({ name_ar: 'form.required' });
  });
  it('maps server field errors', () => {
    expect(serverErrors([{ field: 'code', code: 'DUPLICATE' }, { field: 'body.amount', code: 'OUT_OF_RANGE' }])).toEqual({
      code: 'form.duplicate',
      amount: 'form.invalid',
    });
  });
});

describe('paths', () => {
  it('reads run and payslip ids from the path', () => {
    expect(readPayrollPath(`/payroll/runs/${RUN}`)).toEqual({ runId: RUN, employeeId: null });
    expect(readPayrollPath(`/payroll/runs/${RUN}/payslips/${EMP}/`)).toEqual({ runId: RUN, employeeId: EMP });
    expect(readPayrollPath('/payroll/runs/not-an-id')).toBeNull();
  });
  it('keeps only a valid entity id, a valid pay group id and a valid month from the query', () => {
    expect(readRunsQuery('?month=2026-11&view=list')).toEqual({ entity: null, group: null, month: '2026-11', newMonth: null, view: 'list' });
    expect(readRunsQuery(`?entity=${RUN}`)).toEqual({ entity: RUN, group: null, month: null, newMonth: null, view: 'time' });
    expect(readRunsQuery('?entity=x')).toEqual({ entity: null, group: null, month: null, newMonth: null, view: 'time' });
    expect(readRunsQuery('?new=2026-12')).toEqual({ entity: null, group: null, month: null, newMonth: '2026-12', view: 'time' });
    expect(readRunsQuery(`?entity=${RUN}&group=${EMP}`)).toEqual({ entity: RUN, group: EMP, month: null, newMonth: null, view: 'time' });
    expect(readRunsQuery('?group=x')).toEqual({ entity: null, group: null, month: null, newMonth: null, view: 'time' });
    for (const month of ['2026-13', '2026-00', '2026-1', '12-2026', '2026-12-01', 'x', '']) {
      expect(readRunsQuery(`?entity=${RUN}&new=${month}`)).toEqual({ entity: RUN, group: null, month: null, newMonth: null, view: 'time' });
    }
  });
});

describe('carried to next month (T-0125)', () => {
  const facts = { absent_days: 0, late_minutes: 0, unpaid_leave_days: 0, overtime_minutes: 0, attendance_computed_to: null };

  it('reads the carried lines (none on old payslips), totals them and lists each cap once', () => {
    expect(carriedOf({ facts })).toEqual([]);
    const carried = carriedOf({
      facts: {
        ...facts,
        carried_forward: [
          { code: 'LOAN_INSTALLMENT', amount: 50_000, reason: 'ART_93_HALF_WAGE_CAP' },
          { code: 'DISCIPLINARY_DEDUCTION', amount: 15_000, reason: 'ART_70_MONTHLY_PENALTY_CAP' },
          { code: 'SALARY_ADVANCE', amount: 10_000, reason: 'ART_93_HALF_WAGE_CAP' },
        ],
      },
    });
    expect(carriedTotal(carried)).toBe(75_000);
    expect(carryReasons(carried)).toEqual(['ART_70_MONTHLY_PENALTY_CAP', 'ART_93_HALF_WAGE_CAP']);
    expect(carryReasons([{ code: 'ATTENDANCE_DIFFERENCE_2026_11', amount: 1, reason: 'CONSENT_MISSING' }])).toEqual(['CONSENT_MISSING']);
    // Every reason of the contract is explained (T-0154 B3).
    const damage = (['OBJECTION_PENDING', 'NO_CONTRACT', 'OBJECTION_WINDOW', 'ART_91_MONTHLY_DAMAGE_CAP'] as const).map((reason) => ({ code: 'CUSTODY_DAMAGE', amount: 1, reason, ...(reason === 'OBJECTION_WINDOW' ? { until: '2026-12-31' } : {}) }));
    expect(carryReasons(damage)).toEqual(['ART_91_MONTHLY_DAMAGE_CAP', 'OBJECTION_WINDOW', 'OBJECTION_PENDING', 'NO_CONTRACT']);
    // No last day = he was not told of the charge yet.
    expect(carryReasons([...damage, { code: 'CUSTODY_DAMAGE', amount: 1, reason: 'OBJECTION_WINDOW' }])).toContain('NOT_TOLD');
    expect(isKnownLineCode('CUSTODY_DAMAGE')).toBe(true);
  });
});

describe('attendance counted but not priced (T-0169)', () => {
  const facts = { absent_days: 0, late_minutes: 0, unpaid_leave_days: 0, overtime_minutes: 0, attendance_computed_to: null };

  it('totals the flagged payslips only, and older payslips count as zero', () => {
    expect(notPricedOf({ facts })).toEqual({ early: 0, short: 0, missing: 0, overtime: 0 });
    expect(notPricedInRun([{ facts, warnings: ['NET_NEGATIVE'] }])).toBeNull();
    const flagged = (early: number, short: number, missing: number) => ({
      facts: { ...facts, early_leave_minutes: early, short_minutes: short, missing_punch_days: missing },
      warnings: ['ATTENDANCE_NOT_PRICED'],
    });
    expect(notPricedInRun([flagged(120, 0, 1), { facts, warnings: [] }, flagged(30, 45, 2)])).toEqual({ employees: 2, early: 150, short: 45, missing: 3, overtime: 0 });
  });
});

it('compares with last month only when that month has payslips', () => {
  const item = (change: ComparisonItem['change']) => ({ employee_id: change, change }) as ComparisonItem;
  expect(comparedItems(null)).toBeUndefined();
  expect(comparedItems({ previous_run_id: null, items: [item('NEW')] })).toBeUndefined();
  // A run that was never calculated: the server marks everybody as new.
  expect(comparedItems({ previous_run_id: 'p', items: [item('NEW'), item('NEW')] })).toBeUndefined();
  expect(comparedItems({ previous_run_id: 'p', items: [item('NEW'), item('SAME')] })).toHaveLength(2);
});

describe('the reason of a change', () => {
  it('is asked in the words of the change, and has 3 to 300 characters without the spaces around it', () => {
    expect((['add', 'edit', 'delete'] as const).map((of) => reasonError('  ', of))).toEqual(['reason.error.add', 'reason.error.edit', 'reason.error.delete']);
    expect(reasonError(' لا ', 'edit')).toBe('reason.error.length');
    expect(reasonError('خطأ', 'edit')).toBeNull();
    expect(reasonError('س'.repeat(300), 'add')).toBeNull();
    expect(reasonError('س'.repeat(301), 'add')).toBe('reason.error.length');
  });
});
