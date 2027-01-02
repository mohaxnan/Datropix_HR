import { describe, expect, it } from 'vitest';
import {
  EMPTY_TYPE_FORM,
  SERVER_CODE,
  canPreview,
  discoveredTooLate,
  earliestDiscovery,
  penaltyText,
  stepPenalty,
  typeFormOf,
  validateType,
  validateViolation,
} from './disciplineModel';
import type { ViolationType } from './disciplineTypes';

const TODAY = '2026-12-12';

describe('penaltyText', () => {
  it('reads deductions as a share of a day or as days', () => {
    expect(penaltyText({ kind: 'DEDUCTION', deduction_bp: 2_500, suspension_days: null })).toEqual({ key: 'penalty.deductionPercent', values: { percent: '25' } });
    expect(penaltyText({ kind: 'DEDUCTION', deduction_bp: 15_000, suspension_days: null })).toEqual({ key: 'penalty.deductionDays', values: { days: '1.5' } });
    expect(penaltyText({ kind: 'SUSPENSION', deduction_bp: null, suspension_days: 3 })).toEqual({ key: 'penalty.suspension', values: { days: 3 } });
    expect(penaltyText({ kind: 'DISMISSAL_WITH_AWARD', deduction_bp: null, suspension_days: null })).toEqual({ key: 'penalty.DISMISSAL_WITH_AWARD' });
  });
});

describe('stepPenalty', () => {
  it('turns a percentage into basis points within 1–50000', () => {
    expect(stepPenalty({ kind: 'DEDUCTION', amount: '٢٥' }).penalty).toEqual({ kind: 'DEDUCTION', deduction_bp: 2_500, suspension_days: null });
    expect(stepPenalty({ kind: 'DEDUCTION', amount: '0.01' }).penalty?.deduction_bp).toBe(1);
    expect(stepPenalty({ kind: 'DEDUCTION', amount: '500' }).penalty?.deduction_bp).toBe(50_000);
    expect(stepPenalty({ kind: 'DEDUCTION', amount: '501' }).error).toBe('table.error.deduction');
    expect(stepPenalty({ kind: 'DEDUCTION', amount: '' }).error).toBe('form.required');
  });

  it('keeps suspension days whole, 1–5', () => {
    expect(stepPenalty({ kind: 'SUSPENSION', amount: '5' }).penalty?.suspension_days).toBe(5);
    expect(stepPenalty({ kind: 'SUSPENSION', amount: '6' }).error).toBe('table.error.suspension');
    expect(stepPenalty({ kind: 'SUSPENSION', amount: '1.5' }).error).toBe('table.error.suspension');
    expect(stepPenalty({ kind: 'WRITTEN_WARNING', amount: 'ignored' }).penalty).toEqual({ kind: 'WRITTEN_WARNING', deduction_bp: null, suspension_days: null });
  });
});

describe('validateType', () => {
  it('checks code / section patterns and every step', () => {
    const { errors } = validateType(
      {
        ...EMPTY_TYPE_FORM,
        code: 'Bad Code',
        category: 'work',
        name_ar: 'أ',
        name_en: '',
        steps: [...EMPTY_TYPE_FORM.steps, ...Array.from({ length: 9 }, () => ({ kind: 'DEDUCTION' as const, amount: '', law: false }))],
      },
      { isNew: true },
    );
    expect(errors).toEqual({ code: 'table.error.code', name_en: 'form.required', ...Object.fromEntries(Array.from({ length: 9 }, (_, index) => [`step${index + 1}`, 'form.required'])) });
  });

  it('sends the penalty of the law for a step that follows it, whatever else was typed before', () => {
    const law = [{ kind: 'WRITTEN_WARNING' as const, deduction_bp: null, suspension_days: null }];
    const values = { ...EMPTY_TYPE_FORM, category: 'WORK_HOURS', name_ar: 'أ', name_en: 'A', steps: [{ kind: 'DEDUCTION' as const, amount: 'x', law: true }] };
    expect(validateType(values, { isNew: false, law }).body?.penalties).toEqual(law);
    // Nothing of the law to follow: what is typed counts.
    expect(validateType(values, { isNew: false }).errors).toEqual({ step0: 'table.error.deduction' });
  });

  it('builds the penalties and ignores the code when editing', () => {
    const type: ViolationType = {
      id: 'x',
      code: 'late',
      category: 'WORK_HOURS',
      name_ar: 'تأخر',
      name_en: 'Late',
      active: true,
      needs_verification: true,
      updated_at: '2026-12-01T00:00:00Z',
      penalties: [
        { kind: 'WRITTEN_WARNING', deduction_bp: null, suspension_days: null },
        { kind: 'DEDUCTION', deduction_bp: 500, suspension_days: null },
        { kind: 'DEDUCTION', deduction_bp: 1_000, suspension_days: null },
        { kind: 'SUSPENSION', deduction_bp: null, suspension_days: 1 },
      ],
    };
    const form = typeFormOf(type);
    expect(form.steps.map((step) => step.amount)).toEqual(['', '5', '10', '1']);
    const { body } = validateType(form, { isNew: false });
    expect(body?.penalties).toEqual(type.penalties);
  });
});

describe('validateViolation', () => {
  const base = { employee_id: 'e', violation_code: 'late', occurred_on: '2026-12-10', discovered_on: '', occurred_time: '', severity: '' as const, share: false, investigation_notes: ' said sorry ' };

  it('builds the body (no discovery date = null)', () => {
    expect(validateViolation(base, TODAY, true).body).toEqual({
      employee_id: 'e',
      violation_code: 'late',
      occurred_on: '2026-12-10',
      discovered_on: null,
      investigation_notes: 'said sorry',
      share_with_employee: false,
    });
    expect(validateViolation({ ...base, occurred_time: '08:30', severity: 'HIGH', share: true }, TODAY, true).body).toMatchObject({
      occurred_time: '08:30',
      severity: 'HIGH',
      share_with_employee: true,
    });
  });

  it('checks the dates and the notes', () => {
    expect(validateViolation({ ...base, occurred_on: '2026-12-13' }, TODAY, true).errors.occurred_on).toBe('record.error.future');
    expect(validateViolation({ ...base, occurred_on: '2025-12-11' }, TODAY, true).errors.occurred_on).toBe('record.error.tooOld');
    expect(validateViolation({ ...base, discovered_on: '2026-12-09' }, TODAY, true).errors.discovered_on).toBe('record.error.beforeOccurred');
    expect(validateViolation({ ...base, investigation_notes: '  ' }, TODAY, true).errors.investigation_notes).toBe('form.required');
    // The rule does not ask for words (T-0327): nothing is sent for them.
    expect(validateViolation({ ...base, investigation_notes: '  ' }, TODAY, false).body).not.toHaveProperty('investigation_notes');
  });

  it('refuses a discovery more than 30 days ago (Art. 69), like the server', () => {
    const old = { ...base, occurred_on: '2026-10-01' };
    expect(earliestDiscovery(TODAY)).toBe('2026-11-12');
    expect(discoveredTooLate('2026-11-11', TODAY)).toBe(true);
    expect(discoveredTooLate('2026-11-12', TODAY)).toBe(false);
    expect(discoveredTooLate('', TODAY)).toBe(false);
    expect(validateViolation({ ...old, discovered_on: '2026-11-11' }, TODAY, true).errors.discovered_on).toBe('record.error.discoveredTooLate');
    expect(validateViolation({ ...old, discovered_on: '2026-11-12' }, TODAY, true).body).not.toBeNull();
    expect(SERVER_CODE.DISCOVERED_OVER_30_DAYS_AGO).toBe('record.error.discoveredTooLate');
    // T-0136: nobody records a violation on his own employee record.
    expect(SERVER_CODE.OWN_VIOLATION_RECORD).toBe('record.error.ownRecord');
  });

  it('previews only with employee, type and a past date', () => {
    expect(canPreview(base, TODAY)).toBe(true);
    expect(canPreview({ ...base, violation_code: '' }, TODAY)).toBe(false);
    expect(canPreview({ ...base, occurred_on: '2026-12-20' }, TODAY)).toBe(false);
  });
});
